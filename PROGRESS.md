# 0.1.0 development checkpoint

The comment-to-DM example runs against a simulated Graph server in signed_flow_restart. No live Instagram verification. The core, SDK, webhook, automation, dialogue and operations phases are partial.

## Verification

Linux stable Rust. All eight requested Cargo commands passed, including release build, documentation, formatting and strict Clippy. Ten tests with all features, eight default, five minimal. No doctest cases. Seven examples built with all features. The local registry lookup found no instaflow package. This does not reserve the name.

Criterion quick mode, one synthetic comment. Midpoint estimates for JSON parsing 1.1724 µs, signature verification plus parsing and event extraction 2.0982 µs, keyword match 48.418 ns, rule decoding and validation 1.4516 µs. No network, listener invocation or database in these measurements. Reproduce with cargo bench --all-features --bench events -- --quick.

## Next work

1. Validate account IDs, permission grants, timestamps and payloads with an authorized professional test account. Test successful OAuth exchange and renewal. Add automatic rotation, revocation and typed policy errors.
2. Replace whole-state writes with transactional inbox and contact tables. Add per-action reconciliation for uncertain sends, retention and multi-worker coordination. The current state advances before outbound writes. Crashes or API failures can leave actions unsent and a contact marked in_flight. Review with a human before resetting. No exactly-once guarantee.
3. Extend text-only messages to templates, attachments and other verified events. Add moderation, publishing and insights. Support multiple simultaneous rules, branching, timers, hot reload, richer templates and contact administration. Current JSON is a linear comment-triggered schema. No arbitrary outbound integrations.
4. Add PostgreSQL and Redis, adaptive rate handling, stronger readiness checks, event concurrency by conversation, listener timeouts and end-to-end load tests. Expand Rustdoc, example coverage and platform CI verification. Audit dependencies before deployment. Current tests do not certify production suitability.
