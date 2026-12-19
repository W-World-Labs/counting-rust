### Reference tests · Linux x86_64 · 2026-12-19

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
