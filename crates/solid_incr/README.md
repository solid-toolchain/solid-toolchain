# solid_incr

Research PoC (`docs/research/fine-grained-incremental.md`): a small single-threaded
incremental engine. It has inputs; memos with early cutoff, dependency recording and lazy
pull; revisions; batching (`peek_valid`, `capture`, `insert`); untracked reads and a
tracking-off mode; and LRU eviction that keeps metadata. Not on any default path.
