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
use dragonfly_client_metric::{
    observe_rdma_phase, observe_rdma_read_operations, RdmaOutcome, RdmaPhase,
};
use dragonfly_client_rdma::timing::Stage;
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

struct Admission {
    pieces: Arc<Semaphore>,
    bytes: Option<(Arc<Semaphore>, u32)>,
}

impl Admission {
    fn new(config: &Rdma) -> Result<Option<Self>> {
        let count = config.max_in_flight_pieces;
        if config.max_sessions == 0 {
            return Err(Error::Rdma("maxSessions must be greater than zero".into()));
        }
        let bytes = config.max_in_flight_bytes.as_u64();
        if count == 0 && bytes == 0 {
            return Ok(None);
        }
        if count > config.max_sessions {
            return Err(Error::Rdma("maxInFlightPieces exceeds maxSessions".into()));
        }
        let bytes = u32::try_from(bytes)
            .ok()
            .filter(|bytes| *bytes as usize <= Semaphore::MAX_PERMITS)
            .ok_or_else(|| Error::Rdma("maxInFlightBytes exceeds the admission limit".into()))?;
        let count = if count == 0 {
            config.max_sessions
        } else {
            count
        };
        Ok(Some(Self {
            pieces: Arc::new(Semaphore::new(usize::from(count))),
            bytes: (bytes > 0).then(|| (Arc::new(Semaphore::new(bytes as usize)), bytes)),
        }))
    }

    async fn acquire(
        &self,
        length: u64,
    ) -> Result<(OwnedSemaphorePermit, Option<OwnedSemaphorePermit>)> {
        if let Some((_, limit)) = self.bytes.as_ref() {
            if length > u64::from(*limit) {
                return Err(Error::Rdma(format!(
                    "piece length {length} exceeds maxInFlightBytes {limit}"
                )));
            }
        }
        let pieces = self
            .pieces
            .clone()
            .acquire_owned()
            .await
            .expect("admission is never closed");
        let bytes = match self.bytes.as_ref() {
            Some((limit, _)) => Some(
                limit
                    .clone()
                    .acquire_many_owned(length as u32)
                    .await
                    .expect("admission is never closed"),
            ),
            None => None,
        };
        Ok((pieces, bytes))
    }
}

fn native_outcome(error: &SessionError) -> RdmaOutcome {
    match error {
        SessionError::Timeout(_) => RdmaOutcome::Timeout,
        SessionError::Cancelled => RdmaOutcome::Cancelled,
        _ => RdmaOutcome::Failure,
    }
}

/// An RDMA client that reuses idle sessions across all peer piece downloads.
pub struct RdmaClient {
    config: Rdma,
    budget: ResourceBudget,
    admission: Option<Admission>,
    max_read_bytes: NonZeroUsize,
    slots: Arc<Semaphore>,
    sessions: Arc<Mutex<Sessions>>,
}

impl RdmaClient {
    /// Discovers a local verbs candidate. The session checks compatibility at connect.
    pub async fn new(config: &Rdma) -> Result<Self> {
        if config.timeout.is_zero() || config.timeout > Duration::from_secs(600) {
            return Err(Error::Rdma("timeout must be in (0, 600] seconds".into()));
        }

        let admission = Admission::new(config)?;
        let max_read_bytes = config.max_read_bytes.as_u64();
        if max_read_bytes > rdma::MAX_TRANSFER_SIZE as u64 {
            return Err(Error::Rdma("maxReadBytes must be in 0..=64 MiB".into()));
        }
        let max_read_bytes =
            NonZeroUsize::new(max_read_bytes as usize).unwrap_or(NonZeroUsize::MAX);
        let budget = rdma::budget(config).map_err(|err| Error::Rdma(err.to_string()))?;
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
            admission,
            max_read_bytes,
            slots,
            sessions,
        })
    }

    pub fn resource_budget(&self) -> ResourceBudget {
        self.budget.clone()
    }

    /// Best-effort active admission snapshot. Piece slots may include byte waiters.
    pub fn admission_usage(&self) -> Option<(usize, Option<usize>)> {
        let admission = self.admission.as_ref()?;
        let piece_limit = if self.config.max_in_flight_pieces == 0 {
            self.config.max_sessions
        } else {
            self.config.max_in_flight_pieces
        };
        Some((
            usize::from(piece_limit) - admission.pieces.available_permits(),
            admission
                .bytes
                .as_ref()
                .map(|(permits, limit)| *limit as usize - permits.available_permits()),
        ))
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
        let acquire = Stage::new("session_pool_lock");
        let mut sessions = acquire.finish(Ok::<_, Error>(self.sessions.lock().await))?;
        Self::expire_idle(&mut sessions.idle);
        if let Some(index) = sessions
            .idle
            .iter()
            .rposition(|session| session.addr == addr)
        {
            tracing::debug!(target: "dragonfly_rdma_perf", reused = true);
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
        let connect = Stage::new("session_connect");
        let started = Instant::now();
        let result = connect
            .finish(SessionWorker::connect_with_budget(options, 1, self.budget.clone()).await);
        observe_rdma_phase(
            RdmaPhase::Connect,
            result
                .as_ref()
                .err()
                .map_or(RdmaOutcome::Success, native_outcome),
            started.elapsed(),
        );
        match result {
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
    #[instrument(target = "dragonfly_rdma_perf", level = "debug", skip_all, fields(%addr, %task_id, number, length))]
    pub async fn download_piece(
        &self,
        addr: SocketAddr,
        kind: PieceKind,
        task_id: &str,
        number: u32,
        offset: u64,
        length: u64,
    ) -> Result<(PieceContentStream, u64, String)> {
        let deadline = self
            .admission
            .as_ref()
            .map(|_| Instant::now() + self.config.timeout);
        let permits = match (&self.admission, deadline) {
            (Some(admission), Some(deadline)) => {
                let stage = Stage::new("admission_wait");
                let started = Instant::now();
                let result =
                    tokio::time::timeout_at(deadline.into(), admission.acquire(length)).await;
                let outcome = match result {
                    Err(_) => RdmaOutcome::Timeout,
                    Ok(Err(_)) => RdmaOutcome::Failure,
                    Ok(Ok(_)) => RdmaOutcome::Success,
                };
                observe_rdma_phase(RdmaPhase::Admission, outcome, started.elapsed());
                Some(Arc::new(
                    stage.finish(
                        result
                            .map_err(|_| Error::Rdma("RDMA admission timed out".into()))
                            .and_then(|result| result),
                    )?,
                ))
            }
            _ => None,
        };
        let checkout = Stage::new("session_checkout");
        let started = Instant::now();
        let (connection, outcome) = match deadline {
            Some(deadline) => {
                match tokio::time::timeout_at(deadline.into(), self.checkout(addr)).await {
                    Ok(result) => {
                        let outcome = if result.is_ok() {
                            RdmaOutcome::Success
                        } else {
                            RdmaOutcome::Failure
                        };
                        (result, outcome)
                    }
                    Err(_) => (
                        Err(Error::Rdma("RDMA session checkout timed out".into())),
                        RdmaOutcome::Timeout,
                    ),
                }
            }
            None => {
                let result = self.checkout(addr).await;
                let outcome = if result.is_ok() {
                    RdmaOutcome::Success
                } else {
                    RdmaOutcome::Failure
                };
                (result, outcome)
            }
        };
        observe_rdma_phase(RdmaPhase::Checkout, outcome, started.elapsed());
        let mut connection = checkout.finish(connection)?;
        rdma::record_usage(&self.budget);
        let request = rdma::encode_request(kind, task_id, number);
        // If the async caller is cancelled, the native owner still holds admission
        // until the transfer returns. The caller keeps its share through pool return.
        let worker_permits = permits.clone();
        let max_read_bytes = self.max_read_bytes;
        let transfer = move |session: &mut dragonfly_client_rdma::Session| {
            let _permits = worker_permits;
            let (metadata, export) = match rdma::decode_response(
                &Stage::new("request_ready").finish(session.exchange(&request))?,
                kind,
            )? {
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

            let data = Stage::new("read_total")
                .finish(session.read_lease_segmented(export.region, max_read_bytes))?;
            observe_rdma_read_operations(length.div_ceil(max_read_bytes.get() as u64));
            // Release promises that the matching Read completed and that
            // no further operation will use this export.
            let release = rdma::encode_release(export.id);
            if Stage::new("release_ack").finish(session.exchange(&release))? != release {
                return Err(SessionError::Protocol(
                    "invalid RDMA release acknowledgement",
                ));
            }
            Stage::new("read_pool_clear").finish(session.clear_read_pool())?;
            Ok(Ok((data, metadata.digest)))
        };
        let started = Instant::now();
        let reply = match deadline {
            Some(deadline) => connection.worker.execute_until(deadline, transfer).await,
            None => connection.worker.execute(transfer).await,
        };
        let outcome = match &reply {
            Ok(Ok(_)) => RdmaOutcome::Success,
            Ok(Err(_)) => RdmaOutcome::Failure,
            Err(error) => native_outcome(error),
        };
        observe_rdma_phase(RdmaPhase::Transfer, outcome, started.elapsed());
        rdma::record_usage(&self.budget);
        let reply = reply.map_err(|err| match err {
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

#[cfg(test)]
mod tests {
    use super::*;
    use bytesize::ByteSize;

    #[test]
    fn admission_rejects_zero_sessions_and_limits_above_the_underlying_caps() {
        for config in [
            Rdma {
                max_sessions: 0,
                ..Rdma::default()
            },
            Rdma {
                max_sessions: 1,
                max_in_flight_pieces: 2,
                ..Rdma::default()
            },
            Rdma {
                max_in_flight_bytes: ByteSize::b(u64::from(u32::MAX) + 1),
                ..Rdma::default()
            },
        ] {
            assert!(Admission::new(&config).is_err());
        }
        assert!(Admission::new(&Rdma::default()).unwrap().is_none());
    }

    #[tokio::test]
    async fn admission_enforces_both_limits_and_restores_cancelled_waits() {
        let config = Rdma {
            max_in_flight_pieces: 2,
            max_in_flight_bytes: ByteSize::mib(8),
            ..Rdma::default()
        };
        let admission = Admission::new(&config).unwrap().unwrap();
        assert!(admission.acquire(ByteSize::mib(9).as_u64()).await.is_err());

        let large = Arc::new(admission.acquire(ByteSize::mib(8).as_u64()).await.unwrap());
        let native_owner = large.clone();
        drop(large);
        let wait = admission.acquire(1);
        tokio::pin!(wait);
        assert!(futures::poll!(&mut wait).is_pending());
        drop(native_owner);
        let first = wait.await.unwrap();
        let second = admission.acquire(1).await.unwrap();
        {
            let cancelled = admission.acquire(1);
            tokio::pin!(cancelled);
            assert!(futures::poll!(&mut cancelled).is_pending());
        }
        drop(first);
        drop(second);
        assert!(admission.acquire(ByteSize::mib(8).as_u64()).await.is_ok());
    }
}
