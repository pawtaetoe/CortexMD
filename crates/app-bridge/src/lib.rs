// The Flutter app's bridge into app-core (docs/agent/phase8-native-ui-plan.md, 8d). `api`
// is what flutter_rust_bridge exposes to Dart; `frb_generated` is its generated glue.

mod agent_endpoint;
pub mod api;
mod core_calls;
mod events;
mod frb_generated;
mod page_tree;
mod runtime;
mod side_trees;
