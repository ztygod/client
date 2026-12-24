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

//! Compares the TCP and RDMA Storage piece paths with checksum and file writes.
use bytes::Bytes;
use bytesize::ByteSize;
use clap::{Args, Parser, Subcommand};
use dragonfly_client_config::dfdaemon::{Config, Rdma};
use dragonfly_client_core::{Error, Result};
use dragonfly_client_rdma::MAX_TRANSFER_SIZE;
use dragonfly_client_storage::{
    client::{rdma::RdmaClient, tcp::TCPClient, PieceContentStream},
    rdma::PieceKind,
    server::{rdma::RdmaServer, tcp::TCPServer},
    Storage,
};
use dragonfly_client_util::{
    digest::{Algorithm, Digest},
    id_generator::IDGenerator,
    ratelimiter::new_bandwidth_limiter,
    shutdown::{shutdown_signal, Shutdown},
};
use futures::{stream, StreamExt, TryStreamExt};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use tempfile::tempdir_in;
use tokio::sync::mpsc;

#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Seed and serve the same fixture through both transports.
    Serve {
        #[command(flatten)]
        workload: Workload,
        #[command(flatten)]
        endpoints: Endpoints,
    },
    /// Read, verify and persist the fixture for each matrix entry.
    Run {
        #[command(flatten)]
        workload: Workload,
        #[command(flatten)]
        endpoints: Endpoints,
        /// Number of simultaneous piece transfers per trial.
        #[arg(long, value_delimiter = ',', default_value = "1,8,32", value_parser = clap::value_parser!(u32).range(1..))]
        concurrency: Vec<u32>,
        #[arg(long, default_value_t = 3, value_parser = clap::value_parser!(u32).range(1..))]
        repeats: u32,
    },
}

#[derive(Args)]
struct Workload {
    #[arg(long, value_delimiter = ',', default_value = "64KiB,1MiB,4MiB,16MiB")]
    sizes: Vec<ByteSize>,
    #[arg(long, default_value_t = 128, value_parser = clap::value_parser!(u32).range(1..))]
    pieces: u32,
    /// Existing directory on the filesystem being measured.
    #[arg(long, default_value = ".")]
    work_dir: PathBuf,
}

#[derive(Args)]
struct Endpoints {
    #[arg(long)]
    tcp_addr: SocketAddr,
    /// Omitting the RDMA address runs the TCP baseline alone.
    #[arg(long)]
    rdma_addr: Option<SocketAddr>,
    #[arg(long)]
    rdma_domain: Option<String>,
    /// RDMA transaction timeout in seconds, applied on both peers.
    #[arg(long, default_value_t = Rdma::default().timeout.as_secs(), value_parser = clap::value_parser!(u64).range(1..=600))]
    rdma_timeout_secs: u64,
    #[arg(long, default_value = "768MiB")]
    max_registered_bytes: ByteSize,
}

impl Endpoints {
    fn rdma_config(&self) -> Rdma {
        Rdma {
            domain: self.rdma_domain.clone(),
            max_registered_bytes: self.max_registered_bytes,
            timeout: Duration::from_secs(self.rdma_timeout_secs),
            ..Rdma::default()
        }
    }
}

enum Client {
    Tcp(TCPClient),
    Rdma(RdmaClient, SocketAddr),
}

impl Client {
    async fn download(
        &self,
        task: &str,
        number: u32,
        length: u64,
    ) -> Result<(PieceContentStream, u64, String)> {
        match self {
            Self::Tcp(client) => client.download_piece(number, task).await,
            Self::Rdma(client, addr) => {
                client
                    .download_piece(
                        *addr,
                        PieceKind::Regular,
                        task,
                        number,
                        u64::from(number) * length,
                        length,
                    )
                    .await
            }
        }
    }
}

fn fixture(size: u64) -> Bytes {
    (0..size)
        .map(|i| (i % 251) as u8)
        .collect::<Vec<_>>()
        .into()
}

fn task_id(size: u64) -> String {
    format!("{size:064x}")
}

fn validate(workload: &Workload) -> Result<()> {
    if workload
        .sizes
        .iter()
        .any(|size| !(1..=MAX_TRANSFER_SIZE as u64).contains(&size.as_u64()))
    {
        return Err(Error::InvalidParameter);
    }
    Ok(())
}

async fn serve(workload: Workload, endpoints: Endpoints) -> Result<()> {
    validate(&workload)?;
    let config = Arc::new(Config::default());
    let dir = tempdir_in(workload.work_dir)?;
    let storage = Arc::new(Storage::new(config.clone(), dir.path(), dir.path().into()).await?);
    for length in workload.sizes.into_iter().map(|size| size.as_u64()) {
        let task = task_id(length);
        let bytes = fixture(length);
        storage
            .download_task_started(&task, length, length * u64::from(workload.pieces), None)
            .await?;
        for number in 0..workload.pieces {
            let id = storage.piece_id(&task, number);
            let offset = u64::from(number) * length;
            storage
                .download_piece_started(&id, number, offset, length)
                .await?;
            let mut content = stream::iter([Ok(bytes.clone())]);
            storage
                .download_piece_from_source_finished(
                    &id,
                    &task,
                    offset,
                    length,
                    &mut content,
                    config.storage.write_piece_timeout,
                )
                .await?;
        }
        storage.download_task_finished(&task)?;
    }

    let shutdown = Shutdown::new();
    let (complete, mut completed) = mpsc::unbounded_channel();
    let limiter = Arc::new(new_bandwidth_limiter(ByteSize::gb(1000)));
    if let Some(addr) = endpoints.rdma_addr {
        RdmaServer::start(
            &endpoints.rdma_config(),
            addr,
            storage.clone(),
            limiter.clone(),
            shutdown.clone(),
            complete.clone(),
        )
        .await?;
    }
    let id_generator = Arc::new(IDGenerator::new(
        endpoints.tcp_addr.ip().to_string(),
        "benchmark".into(),
        false,
    ));
    let mut server = TCPServer::new(
        config,
        endpoints.tcp_addr,
        id_generator,
        storage,
        limiter,
        shutdown.clone(),
        complete.clone(),
    );
    println!(
        "starting storage listeners, uploader PID {}",
        std::process::id()
    );
    let result = tokio::select! {
        result = server.run() => result,
        _ = shutdown_signal() => Ok(()),
    };
    shutdown.trigger();
    drop(server);
    drop(complete);
    completed.recv().await;
    result
}

fn cpu_seconds() -> std::io::Result<f64> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::uninit();
    // SAFETY: getrusage initializes the caller-owned structure on success.
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    let usage = unsafe { usage.assume_init() };
    let seconds = |time: libc::timeval| time.tv_sec as f64 + time.tv_usec as f64 / 1_000_000.0;
    Ok(seconds(usage.ru_utime) + seconds(usage.ru_stime))
}

async fn run(
    workload: Workload,
    endpoints: Endpoints,
    concurrency: Vec<u32>,
    repeats: u32,
) -> Result<()> {
    validate(&workload)?;
    println!("protocol,piece_bytes,concurrency,repeat,started_unix_ms,bytes,seconds,mib_per_second,p50_ms,p95_ms,client_cpu_seconds");
    let config = Arc::new(Config::default());
    for length in workload.sizes.iter().map(ByteSize::as_u64) {
        let digest = Digest::new(
            Algorithm::Crc32,
            crc32fast::hash(&fixture(length)).to_string(),
        )
        .to_string();
        let task = task_id(length);
        let total_bytes = u64::from(workload.pieces) * length;
        for concurrent in &concurrency {
            let mut transports = [("tcp", Vec::new()), ("rdma", Vec::new())];
            for rep in 1..=repeats {
                for (protocol, speeds) in &mut transports {
                    let protocol = *protocol;
                    if protocol == "rdma" && endpoints.rdma_addr.is_none() {
                        continue;
                    }
                    let client = match (protocol, endpoints.rdma_addr) {
                        ("rdma", Some(addr)) => {
                            Client::Rdma(RdmaClient::new(&endpoints.rdma_config()).await?, addr)
                        }
                        _ => Client::Tcp(TCPClient::new(
                            config.clone(),
                            endpoints.tcp_addr.to_string(),
                        )),
                    };
                    let dir = tempdir_in(&workload.work_dir)?;
                    let storage =
                        Storage::new(config.clone(), dir.path(), dir.path().into()).await?;
                    storage
                        .download_task_started(&task, length, total_bytes, None)
                        .await?;
                    let epoch = SystemTime::now()
                        .duration_since(SystemTime::UNIX_EPOCH)
                        .map_err(std::io::Error::other)?
                        .as_millis();
                    let cpu = cpu_seconds()?;
                    let start = Instant::now();
                    let mut latencies = stream::iter(0..workload.pieces)
                        .map(|number| {
                            download_and_write(
                                &client,
                                &storage,
                                &task,
                                &digest,
                                number,
                                length,
                                config.storage.write_piece_timeout,
                            )
                        })
                        .buffer_unordered(*concurrent as usize)
                        .try_collect::<Vec<_>>()
                        .await?;
                    let elapsed = start.elapsed().as_secs_f64();
                    let cpu = cpu_seconds()? - cpu;
                    storage.download_task_finished(&task)?;
                    latencies.sort_unstable();
                    let percentile_ms = |percentile: usize| {
                        let rank = (latencies.len() * percentile).div_ceil(100);
                        latencies[rank - 1].as_secs_f64() * 1000.0
                    };
                    let speed = total_bytes as f64 / (1024.0 * 1024.0 * elapsed);
                    println!("{protocol},{length},{concurrent},{rep},{epoch},{total_bytes},{elapsed:.6},{speed:.3},{:.3},{:.3},{cpu:.6}", percentile_ms(50), percentile_ms(95));
                    speeds.push(speed);
                }
                transports.reverse();
            }
            for (protocol, speeds) in transports {
                if speeds.is_empty() {
                    continue;
                }
                let mean = speeds.iter().sum::<f64>() / f64::from(repeats);
                let deviation = (speeds
                    .iter()
                    .map(|speed| (speed - mean).powi(2))
                    .sum::<f64>()
                    / f64::from(repeats))
                .sqrt();
                eprintln!("{protocol} {length} bytes at {concurrent} concurrent: {mean:.3} ± {deviation:.3} MiB/s (population SD)");
            }
        }
    }
    Ok(())
}

async fn download_and_write(
    client: &Client,
    storage: &Storage,
    task: &str,
    expected_digest: &str,
    number: u32,
    length: u64,
    timeout: Duration,
) -> Result<Duration> {
    let start = Instant::now();
    let offset = u64::from(number) * length;
    let id = storage.piece_id(task, number);
    storage
        .download_piece_started(&id, number, offset, length)
        .await?;
    let (mut content, remote_offset, digest) = client.download(task, number, length).await?;
    if remote_offset != offset || digest != expected_digest {
        return Err(Error::Unknown(format!(
            "unexpected fixture metadata for piece {number}"
        )));
    }
    storage
        .download_piece_from_parent_finished(
            &id,
            task,
            offset,
            length,
            &digest,
            "benchmark",
            &mut content,
            timeout,
        )
        .await?;
    Ok(start.elapsed())
}

#[tokio::main]
async fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Serve {
            workload,
            endpoints,
        } => serve(workload, endpoints).await,
        Command::Run {
            workload,
            endpoints,
            concurrency,
            repeats,
        } => run(workload, endpoints, concurrency, repeats).await,
    }
}
