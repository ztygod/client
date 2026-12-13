/*
 *     Copyright 2026 The Dragonfly Authors
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *      http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

use super::PieceContentStream;
use crate::rdma::{self, PieceKind};
use bytes::Bytes;
use dragonfly_client_config::dfdaemon::Rdma;
use dragonfly_client_core::{Error, Result};
use dragonfly_client_rdma::{
    probe, ProbeOptions, ProbeResult, ResourceBudget, SessionError, SessionWorker,
};
use futures::{stream, StreamExt};
use lru::LruCache;
use std::collections::VecDeque;
use std::net::SocketAddr;
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, OwnedSemaphorePermit, Semaphore};
use tracing::instrument;

const IDLE_TIMEOUT: Duration = Duration::from_secs(10);
const RETRY_DELAY: Duration = Duration::from_secs(5);
const FAILED_PEERS_CAPACITY: NonZeroUsize = NonZeroUsize::new(256).unwrap();

struct Connection {
    worker: SessionWorker,
    slot: OwnedSemaphorePermit,
}

struct IdleSession {
    addr: SocketAddr,
    connection: Connection,
    since: Instant,
}

struct Sessions {
    idle: VecDeque<IdleSession>,
    retry_at: LruCache<SocketAddr, Instant>,
}

/// An RDMA client that reuses idle sessions across all peer piece downloads.
pub struct RdmaClient {
    config: Rdma,
    budget: ResourceBudget,
    slots: Arc<Semaphore>,
    sessions: Arc<Mutex<Sessions>>,
}

impl RdmaClient {
    /// Discovers a local verbs candidate. The session checks compatibility at connect.
    pub async fn new(config: &Rdma) -> Result<Self> {
        if config.timeout.is_zero() || config.timeout > Duration::from_secs(600) {
            return Err(Error::Rdma("timeout must be in (0, 600] seconds".into()));
        }

        let options = ProbeOptions {
            domain: config.domain.clone(),
            ..ProbeOptions::default()
        };
        let result = tokio::task::spawn_blocking(move || probe(&options))
            .await
            .map_err(|err| Error::Rdma(err.to_string()))?
            .map_err(|err| Error::Rdma(err.to_string()))?;
        if let ProbeResult::Unavailable(reason) = result {
            return Err(Error::Rdma(reason.to_string()));
        }

        let budget = rdma::budget(config).map_err(|err| Error::Rdma(err.to_string()))?;
        let sessions = Arc::new(Mutex::new(Sessions {
            idle: VecDeque::new(),
            retry_at: LruCache::new(FAILED_PEERS_CAPACITY),
        }));
        let pool = Arc::downgrade(&sessions);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(IDLE_TIMEOUT / 2).await;
                let Some(sessions) = pool.upgrade() else {
                    break;
                };
                Self::expire_idle(&mut sessions.lock().await.idle);
            }
        });
        let slots = Arc::new(Semaphore::new(budget.limits().max_sessions));
        Ok(Self {
            config: config.clone(),
            budget,
            slots,
            sessions,
        })
    }

    pub fn resource_budget(&self) -> ResourceBudget {
        self.budget.clone()
    }

    fn expire_idle(idle: &mut VecDeque<IdleSession>) {
        while idle
            .front()
            .is_some_and(|session| session.since.elapsed() >= IDLE_TIMEOUT)
        {
            idle.pop_front();
        }
    }

    async fn checkout(&self, addr: SocketAddr) -> Result<Connection> {
        let mut sessions = self.sessions.lock().await;
        Self::expire_idle(&mut sessions.idle);
        if let Some(index) = sessions
            .idle
            .iter()
            .rposition(|session| session.addr == addr)
        {
            return Ok(sessions
                .idle
                .remove(index)
                .expect("idle session index came from the queue")
                .connection);
        }
        if sessions
            .retry_at
            .get(&addr)
            .is_some_and(|retry_at| *retry_at > Instant::now())
        {
            return Err(Error::Rdma(format!(
                "connection to {addr} is in retry backoff"
            )));
        }

        // The pool slot covers checkout and eviction. The native permit
        // stays with the session until provider cleanup succeeds.
        let slot = match self.slots.clone().try_acquire_owned() {
            Ok(slot) => {
                drop(sessions);
                slot
            }
            Err(_) => {
                let IdleSession {
                    connection: Connection { mut worker, slot },
                    ..
                } = sessions
                    .idle
                    .pop_front()
                    .ok_or_else(|| Error::Rdma("all client sessions are in use".into()))?;
                // Free the native session before reusing its admission slot.
                drop(sessions);
                worker
                    .close()
                    .await
                    .map_err(|err| Error::Rdma(err.to_string()))?;
                slot
            }
        };

        let options = rdma::options(&self.config, addr);
        match SessionWorker::connect_with_budget(options, 1, self.budget.clone()).await {
            Ok(worker) => Ok(Connection { worker, slot }),
            Err(err) => {
                if !matches!(err, SessionError::ResourceLimit { .. }) {
                    self.sessions
                        .lock()
                        .await
                        .retry_at
                        .put(addr, Instant::now() + RETRY_DELAY);
                }
                Err(Error::Rdma(err.to_string()))
            }
        }
    }

    /// Reads a complete piece and confirms release before giving storage the payload.
    #[instrument(level = "debug", skip_all, fields(%addr, number))]
    pub async fn download_piece(
        &self,
        addr: SocketAddr,
        kind: PieceKind,
        task_id: &str,
        number: u32,
        offset: u64,
        length: u64,
    ) -> Result<(PieceContentStream, u64, String)> {
        let mut connection = self.checkout(addr).await?;
        let request = rdma::encode_request(kind, task_id, number);
        let reply = connection
            .worker
            .execute(move |session| {
                session.send(&request)?;
                let (metadata, export) = match rdma::decode_response(&session.receive()?, kind)? {
                    Ok(value) => value,
                    Err(err) => return Ok(Err(err)),
                };
                if metadata.number != number {
                    return Err(SessionError::Protocol("RDMA piece number mismatch"));
                }
                if metadata.offset != offset {
                    return Err(SessionError::Protocol("RDMA piece offset mismatch"));
                }
                if metadata.length != length {
                    return Err(SessionError::Protocol("RDMA piece length mismatch"));
                }
                if metadata.digest.is_empty() {
                    return Err(SessionError::Protocol("RDMA piece digest is missing"));
                }

                let data = session.read_lease(export.region)?;
                // Release promises that the matching Read completed and that
                // no further operation will use this export.
                let release = rdma::encode_release(export.id);
                session.send(&release)?;
                if session.receive()? != release {
                    return Err(SessionError::Protocol(
                        "invalid RDMA release acknowledgement",
                    ));
                }
                session.clear_read_pool()?;
                Ok(Ok((data, metadata.digest)))
            })
            .await
            .map_err(|err| match err {
                SessionError::Cancelled => Error::RdmaCancelled,
                _ => Error::Rdma(err.to_string()),
            })?;

        // A native error bypasses the idle pool. A Vortex status can reuse the session.
        self.sessions.lock().await.idle.push_back(IdleSession {
            addr,
            connection,
            since: Instant::now(),
        });
        let (data, digest) =
            reply.map_err(|err| Error::VortexProtocolStatus(err.code, err.message))?;
        let stream = stream::iter([Ok(Bytes::from_owner(data))]).boxed();
        Ok((stream, offset, digest))
    }
}
