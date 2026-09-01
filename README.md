# Benchmarking Suite Methodology & Architecture

This directory contains the automated performance benchmarking harness and framework implementations for evaluating **Lariv** alongside other web frameworks and ERP engines (**Django ASGI**, **Django WSGI**, **Odoo**, and **Frappe**).

The benchmark harness is implemented in Rust (`benchmark-harness`) for maximum throughput, low measurement overhead, and high-concurrency client simulation.

---

## Table of Contents

1. [Architecture & Harness Design](#architecture--harness-design)
2. [Tested Targets & Framework Matrix](#tested-targets--framework-matrix)
3. [Benchmark Workflows & Methodologies](#benchmark-workflows--methodologies)
   - [1. CRUD Benchmark (`crud`)](#1-crud-benchmark-crud)
   - [2. Counter Benchmark (`counter`)](#2-counter-benchmark-counter)
   - [3. AI Benchmark (`task`)](#3-ai-benchmark-task)
   - [4. WebSocket Benchmark (`websocket`)](#4-websocket-benchmark-websocket)
4. [Metrics & Measurement Methodology](#metrics--measurement-methodology)
5. [Database Isolation & Cleanup](#database-isolation--cleanup)
6. [CLI & Execution Options](#cli--execution-options)
7. [Plotting Results](#plotting-results)

---

## Architecture & Harness Design

The benchmarking runner is built using [hyper](https://github.com/hyperium/hyper) for HTTP benchmarks and [tokio-tungstenite](https://github.com/snapview/tokio-tungstenite) for WebSocket benchmarks.

### Key Harness Features

- **Concurrent Worker Pools**: A configurable number of concurrent Tokio worker tasks (`workers = [1, 50, 500]`) execute test cycles in parallel against target backends.
- **TCP Connection Monitoring (`ConnTracker`)**: Wraps TCP connections at the connector layer to monitor active sockets dynamically. Computes exact time-weighted continuous averages and peak active socket counts without polling loops.
- **Exact Elapsed Timing & RPS Bucketing**: Computes true `Average RPS` by dividing total completed requests by the actual measured elapsed duration. Request-per-second counts are grouped into 1-second time buckets to record peak `Max RPS` spikes.
- **Payload Decompression & Wire Measurement**: Accurate calculation of wire data transfer (HTTP headers + body). For Gzip-compressed responses, bytes sent/received reflect wire footprint while response bodies are uncompressed in memory for payload validation.
- **Connection Pool Tuning**: A single tuned Hyper client per benchmark run with keep-alive, `tcp_nodelay`, and `pool_max_idle_per_host` set to the worker count.

---

## Tested Targets & Framework Matrix

Targets are configured via `config.toml` and mapped to supported benchmark types:

| Target | Port / Protocol | Supported Benchmarks |
| :--- | :--- | :--- |
| **Lariv Local Server** | `http://localhost:8123` | `crud`, `counter`, `task`, `websocket` |
| **Lariv RS Local Server** | `http://localhost:8128` | `crud`, `counter`, `task`, `websocket` |
| **Django Local Server (ASGI)** | `http://localhost:8124` | `crud`, `counter`, `task`, `websocket` |
| **Django Local Server (WSGI)** | `http://localhost:8125` | `crud`, `counter`, `task` *(WSGI excludes WebSockets)* |
| **Odoo Local Server** | `http://localhost:8126` | `crud`, `counter`, `task`, `websocket` |
| **Frappe Local Server** | `http://localhost:8127` | `crud`, `counter`, `task`, `websocket` |

---

## Benchmark Workflows & Methodologies

### 1. CRUD Benchmark (`crud`)

* **Endpoint**: `/api/articles/` (List/Create) and `/api/articles/<id>/` (Detail/Update/Delete)
* **Objective**: Evaluate database ORM read/write performance, CRUD query efficiency, JSON serialization/deserialization overhead, and HTTP request routing under concurrent load.
* **ID Pool Management (`SafeIDPool`)**:
  - Maintains a thread-safe pool of newly created article IDs.
  - Used by workers to select valid targets for `PUT` (updates) and `DELETE` actions.

#### Workflow Distribution
Each worker continuously selects one of 3 workflows with equal probability:

1. **Workflow 1: Write & Mutation Heavy** (33.3% choice):
   - **Create (1/3)**: Sends `POST /api/articles/` with payload `{"title":"W1_<rand5>","content":"Content_<rand10>"}`. On HTTP 201 Created, extracts article `id` into `SafeIDPool`.
   - **Update (1/3)**: Retrieves a random ID from the newest 50 IDs in `SafeIDPool` and sends `PUT /api/articles/<id>/`. Falls back to Create if pool is empty.
   - **Delete (1/3)**: If `SafeIDPool` size exceeds 100 entries, removes the oldest ID and issues `DELETE /api/articles/<id>/`. Otherwise, falls back to Create.

2. **Workflow 2: Read & Fetch Heavy** (33.3% choice):
   - **Create (1/3)**: `POST /api/articles/` with title `W2_<rand5>`.
   - **List (1/3)**: Sends `GET /api/articles/` to retrieve all stored articles.
   - **Delete (1/3)**: If pool size > 100, deletes oldest ID via `DELETE /api/articles/<id>/`. Otherwise, falls back to List (`GET`).

3. **Workflow 3: Search & Filter Heavy** (33.3% choice):
   - **Create (1/3)**: `POST /api/articles/` with title `W3_<rand5>`.
   - **Filtered Search (1/3)**: Selects a random character (`a-z`) and requests `GET /api/articles/?title=<char>`.
   - **Delete (1/3)**: If pool size > 100, deletes oldest ID. Otherwise, falls back to List (`GET`).

---

### 2. Counter Benchmark (`counter`)

* **Endpoint**: `/api/counter/`
* **Objective**: Measure raw HTTP framework routing performance, CPU overhead, and JSON parsing/encoding speed without database I/O.
* **Methodology**:
  - Workers send HTTP `POST` requests containing JSON payload `{"counter": 42}`.
  - The server decodes JSON, increments the value by 1 (`43`), and responds with JSON `{"counter": 43}`.

---

### 3. AI Benchmark (`task`)

* **Endpoints**:
  - Submission: `POST /api/task/`
  - Status Polling: `GET /api/task/<task_id>/`
* **Objective**: Test async job scheduling, worker queue execution, non-blocking request handling, and status polling efficiency.
* **Methodology**:
  - Each worker executes a complete 2-phase lifecycle per iteration:
    1. **Task Submission**: Worker sends `POST /api/task/` with plain text body `"42"`.
    2. **Status Polling**: Worker polls `GET /api/task/<task_id>/` until completion.
  - **Completion Criterion**: Status equals `"completed"` with `result: 43`.
  - Latency spans from initial submission to final completed poll response.

---

### 4. WebSocket Benchmark (`websocket`)

* **Endpoint**: `/api/ws/`
* **Objective**: Measure full-duplex WebSocket connection handling across small, medium, and large payloads.
* **Payload Matrix (9 Stages)**: 3×3 matrix of client request and server response payload sizes (`small`, `medium`, `large`).

#### Methodology
- Persistent WebSocket connections (`ws://<host>/api/ws/`) are opened per worker.
- Worker sends JSON frame `{ "query": "<requested_server_size>", "data": <client_payload_data> }`.
- Server echoes back the requested response size.
- Records round-trip latency, RPS, connection count, and data volume.

---

## Metrics & Measurement Methodology

During each benchmark permutation, the runner collects:

- **Total / Success / Failed Requests**
- **Average RPS** and **Max RPS** (1-second buckets)
- **Average / Max Latency** (nanoseconds internally, displayed as ms in logs)
- **Average / Max TCP Connections** (time-weighted via `ConnTracker`)
- **Bytes Sent / Received** (wire size; gzip decompressed for validation)

All metrics are written to `benchmark_metrics.json`. Use the Python plotting tools to generate comparison charts.

---

## Database Isolation & Cleanup

After every CRUD benchmark run:
- The harness waits 1 second and executes `POST /api/truncate/`.
- Target backends reset their article tables before the next permutation.

---

## CLI & Execution Options

Build the release binary first (required for fair throughput numbers):

```bash
cargo build --release
```

Run all benchmarks:

```bash
cargo run --release -- -all
```

Run specific benchmark suites:

```bash
cargo run --release -- -crud
cargo run --release -- -counter
cargo run --release -- -task
cargo run --release -- -ws
```

Custom configuration file:

```bash
cargo run --release -- -config config.toml -all
```

Or run the compiled binary directly:

```bash
./target/release/benchmark-harness -all
```

### Validation

1. Start a target server (e.g. Lariv RS on `:8128`).
2. Smoke test: `cargo run --release -- -counter -config config.toml`
3. Verify console summary and `benchmark_metrics.json` output.
4. Generate plots: `python generate_plots.py`

---

## Plotting Results

The harness writes structured JSON only. Use the existing Python tools for visualization:

```bash
python generate_plots.py   # generates PNG charts via Gnuplot
python plot_gui.py         # Tkinter GUI over benchmark_metrics.json
```

Both tools read `benchmark_metrics.json` directly — no changes required after the Rust migration.
