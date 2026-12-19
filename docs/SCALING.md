### Reference tests · Linux x86_64 · 2026-12-19

#### Adaptive tuning · 2026-12-19

The same binary ran with `COUNTING_AUTOTUNE=off` and `on`. The fixed setting used four HTTP workers plus eight shard workers on the physical host or three on each VM. The tuner could also dispatch handlers to eight workers on the physical host or two on the VMs, and use four or one shard workers respectively. Network I/O stayed on the original runtime. Each process started fresh. Results include exploration, workload changes and rollbacks. Short trials may finish before a full search completes.

The physical host had 256 logical CPUs, with 32 assigned to the service and a 25% test group memory ceiling. Each VM had eight logical CPUs, with four assigned to the service and a 1 GiB group ceiling. All used loopback HTTP, idle scheduling, RAM-backed files and one-second background persistence. The separate home and image runs each used 1,024 warm-ups and 22,000 timed requests. The mixed runs alternated the same two routes equally with 2,048 warm-ups and 44,000 timed requests. Each number is a median over three trials. P99 is measured at the client. The tuner sees the time from handler entry through storage acknowledgment and response construction.

| Host | Clients | Route | Fixed req/s | Auto req/s | Change | Fixed P99 ms | Auto P99 ms |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: |
| Physical | 64 | home | 26,721 | 26,693 | -0.1% | 9.932 | 9.419 |
| Physical | 64 | image | 31,877 | 31,758 | -0.4% | 4.437 | 4.842 |
| Physical | 96 | mix | 35,777 | 36,211 | +1.2% | 5.995 | 5.703 |
| Physical | 128 | home | 29,179 | 29,045 | -0.5% | 9.048 | 11.947 |
| Physical | 128 | image | 36,042 | 35,134 | -2.5% | 7.076 | 7.357 |
| Physical | 16 | mix | 15,048 | 15,092 | +0.3% | 3.023 | 3.031 |
| VM A | 64 | home | 4,978 | 4,974 | -0.1% | 38.585 | 39.797 |
| VM A | 64 | image | 10,245 | 10,246 | +0.0% | 13.840 | 14.423 |
| VM A | 96 | mix | 7,295 | 7,219 | -1.0% | 32.846 | 33.170 |
| VM A | 128 | home | 5,218 | 5,110 | -2.1% | 78.307 | 81.647 |
| VM A | 128 | image | 11,420 | 10,912 | -4.4% | 21.640 | 23.154 |
| VM B | 64 | home | 6,397 | 6,207 | -3.0% | 35.654 | 37.804 |
| VM B | 64 | image | 17,105 | 16,388 | -4.2% | 11.247 | 11.695 |
| VM B | 96 | mix | 9,687 | 9,797 | +1.1% | 31.875 | 29.159 |
| VM B | 128 | home | 6,308 | 6,340 | +0.5% | 78.912 | 79.803 |
| VM B | 128 | image | 18,078 | 17,247 | -4.6% | 19.992 | 18.871 |

All 2,762,880 requests across 60 process runs were verified after reopening redb. Both PV counters matched and each request ID, method, path and status was checked. No trial was discarded for a performance regression. Physical 128-client home P99 increased during exploration. The physical host rolled back probes without completing a full four-way selection. The VM tests also exercised selection. Compare with a pinned configuration when operating under a strict tail latency target.

#### Single-process sharding · 2026-12-19

Each arrow compares b5694d5 with the sharded build on the same machine. One process, one database, one hot image project, one referrer, rotating user agents and the same buffered HTTP client on both builds. Each cell is the median of three runs. Each run included both routes with 1,024 warmup and 22,000 timed requests each. All 3,039,168 requests across these 66 runs were verified after shutdown by reopening redb and checking both counts and every ID, method, path and status. The tests used loopback HTTP, RAM-backed storage, idle priority and one-second background persistence. They measure application throughput, with no TLS, external geolocation data or physical disk latency.

The dual-socket host had 128 physical cores, 256 logical CPUs and 472 GiB of RAM. Its test group had a 25% memory ceiling. The four-worker runs used 32 logical CPUs for the service. Auto runs exposed all 256 at startup and selected 128 on one NUMA node. Both configurations chose eight aggregation workers. Each VM had eight logical CPUs and 8 GiB nominal RAM. Four CPUs ran the service, two drove traffic and two were reserved. Each VM test group had a 1 GiB ceiling and selected three aggregation workers.

| System | HTTP workers | Clients | Home req/s | Change | Home P99 ms | Pixel req/s | Change | Pixel P99 ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Physical | 4 | 32 | 21,014 → 21,185 | +0.8% | 4.71 → 4.58 | 20,421 → 29,404 | +44.0% | 3.71 → 3.43 |
| Physical | 4 | 128 | 29,021 → 29,214 | +0.7% | 9.08 → 9.02 | 19,948 → 40,234 | +101.7% | 9.23 → 6.59 |
| Physical | 4 | 256 | 28,635 → 28,528 | -0.4% | 23.26 → 27.86 | 19,369 → 37,400 | +93.1% | 17.49 → 23.27 |
| Physical · auto | 8 | 128 | 32,295 → 32,201 | -0.3% | 20.79 → 19.89 | 19,396 → 35,244 | +81.7% | 9.46 → 7.07 |
| Physical · auto | 16 | 128 | 32,250 → 32,601 | +1.1% | 18.66 → 18.88 | 20,296 → 35,141 | +73.1% | 9.63 → 6.42 |
| VM A | 4 | 32 | 4,464 → 4,205 | -5.8% | 19.92 → 21.28 | 7,185 → 8,658 | +20.5% | 10.76 → 10.92 |
| VM A | 4 | 128 | 5,292 → 4,940 | -6.7% | 79.40 → 83.67 | 7,799 → 10,966 | +40.6% | 25.58 → 24.81 |
| VM A | 4 | 256 | 4,542 → 4,486 | -1.2% | 175.22 → 180.21 | 7,439 → 10,226 | +37.5% | 49.90 → 44.40 |
| VM B | 4 | 32 | 5,380 → 5,126 | -4.7% | 18.99 → 20.38 | 10,056 → 14,140 | +40.6% | 9.40 → 8.07 |
| VM B | 4 | 128 | 5,591 → 5,630 | +0.7% | 85.98 → 82.63 | 10,978 → 17,230 | +57.0% | 23.59 → 20.59 |
| VM B | 4 | 256 | 5,817 → 5,641 | -3.0% | 154.01 → 151.29 | 11,406 → 16,997 | +49.0% | 38.63 → 35.92 |

At 128 clients and four HTTP workers on the physical machine, the pixel coordinator used 0.78 CPU and the aggregation workers together used 0.80 CPU, measured from thread scheduler time. Previously the writer used 1.00 CPU. These gains include combining identical dimensions and updating presence once per batch. For the home route, the HTTP threads used 3.95 CPUs and the shard pool used 0.01 CPU. At 256 clients both P99 values increased on that machine. Choose concurrency from latency measurements as well as throughput.

#### Earlier measurements

These are separate engineering measurements, not reruns on the release runner. Each row is the median of three rounds. Every process used a fresh private redb database and a loopback HTTP client. For each route, 1,024 warmup and 22,000 timed requests per process. After reopening each database, both PV counters and every request ID, method, route and status were checked. No TLS or external geolocation files. The temporary databases used RAM-backed filesystems, so these results do not establish durable disk throughput or power-loss safety.

#### Virtual machines

Each VM had 8 logical CPUs, 8 GiB nominal RAM and one NUMA node. Four CPUs served HTTP, two generated requests and two were reserved. Each test group had a 1 GiB memory limit and idle CPU priority. A and B expose different CPU feature sets. Generic and v3 are builds of 12c124e with 4 HTTP workers, a 64 MiB early checkpoint threshold and a 1 GiB on-demand page cache ceiling. The v2.2.0 baseline uses 2 workers and an 8 MiB threshold. All use one writer and one-second background persistence.

| VM | Build | Clients | Home req/s | Home P99 ms | Pixel req/s | Pixel P99 ms |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| A | v2.2.0 | 128 | 1,662 | 138.985 | 1,369 | 125.278 |
| A | Generic | 32 | 3,187 | 34.351 | 6,377 | 11.128 |
| A | Generic | 128 | 3,323 | 152.678 | 7,049 | 31.142 |
| A | Generic | 256 | 3,395 | 281.577 | 6,880 | 57.453 |
| A | x86-64-v3 | 128 | 3,173 | 163.651 | 7,249 | 30.085 |
| B | v2.2.0 | 128 | 2,479 | 93.441 | 2,542 | 79.600 |
| B | Generic | 32 | 5,623 | 19.367 | 11,303 | 8.613 |
| B | Generic | 128 | 4,916 | 111.367 | 10,986 | 24.953 |
| B | Generic | 256 | 5,794 | 186.258 | 10,427 | 39.432 |
| B | x86-64-v3 | 128 | 5,708 | 101.015 | 12,052 | 23.027 |

#### Single process and independent partitions

Two sockets, 128 physical cores, 256 logical CPUs, two NUMA nodes, 472 GiB visible memory. The group budget includes clients. Fixed configuration uses 12c124e. Adaptive configuration uses the candidate memory planner, a group limit of 25% of visible RAM and up to 256 MiB of journal data before an early checkpoint. Cache ceilings are divided by the configured instance count. Both configurations retain the one-second time trigger. The 256-worker experiment raises the production worker cap for that test only.

A total of 256 clients is divided among instances. Each instance receives its own stream of requests and owns a separate database. Throughput divides total timed requests by the slowest client group's elapsed time. Per-instance CPU sets are disjoint for partitioned tests. Each instance has a separate load generator with 8 CPUs for a single instance, 4 per instance for 2–8 instances and 2 per instance for 16 instances. Single-instance load generators share the host CPU set. The partitioned rows measure independent sites with direct routing. They do not measure replication, load balancing or a shared counter.

| Group GiB | Instances | Logical CPUs each | HTTP workers each | NUMA | Home req/s | Pixel req/s | Pixel P99 ms |
| ---: | ---: | ---: | ---: | --- | ---: | ---: | ---: |
| 6 | 1 | 128 | 4 | auto | 23,994 | 18,911 | 16.820 |
| 6 | 1 | 256 | 4 | off | 22,019 | 16,931 | 20.295 |
| 6 | 1 | 256 | 64 | off | 22,707 | 16,482 | 24.739 |
| 6 | 1 | 256 | 256 | off | 22,651 | 18,773 | 21.055 |
| 6 | 2 | 12 | 4 | auto | 33,249 | 38,587 | 9.458 |
| 6 | 4 | 12 | 4 | auto | 60,437 | 80,405 | 5.006 |
| 6 | 8 | 12 | 4 | auto | 95,902 | 137,756 | 3.322 |
| 118 | 1 | 128 | 4 | auto | 21,044 | 20,137 | 15.635 |
| 118 | 1 | 256 | 4 | off | 21,105 | 16,790 | 20.047 |
| 118 | 1 | 256 | 64 | off | 21,994 | 17,682 | 23.383 |
| 118 | 1 | 256 | 256 | off | 22,851 | 19,188 | 21.111 |
| 118 | 2 | 12 | 4 | auto | 34,090 | 45,335 | 8.107 |
| 118 | 4 | 12 | 4 | auto | 56,387 | 87,379 | 4.757 |
| 118 | 8 | 12 | 4 | auto | 92,197 | 157,875 | 3.227 |
| 118 | 16 | 6 | 4 | auto | 103,032 | 261,750 | 3.182 |

#### Where time went

With 128 clients, 32 allowed CPUs and 4 HTTP workers, the instrumented single writer used 99.7% of a CPU for pixel traffic. It spent 51.55 µs per request on average in the median round. That predicts about 19,400 requests/s, close to the observed 19,673. In a separate, more detailed run, 28.93 µs went to dimension and counter aggregation and 10.49 µs to presence updates. These are separate measurements and should not be added across runs. For HTML, reusing the load generator response buffer changed measured throughput from 20,153 to 28,795 requests/s. Client overhead matters.

The cache budget is a ceiling, not a reservation. More RAM and more HTTP threads alone did not remove serialization. The production binary keeps a single writer for each database. Never point multiple instances at the same redb file.
