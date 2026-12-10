//! Every device Firmob supports. A new plugin adds one line here and one in Cargo.toml.
use firmob_plugin::Plugin;

pub fn plugins() -> Vec<&'static dyn Plugin> {
    vec![
        &firmob_creative_xf1::PLUGIN,
        #[cfg(feature = "demo")]
        firmob_demo::plugin(),
    ]
}

pub fn find(id: &str) -> Option<&'static dyn Plugin> {
    plugins().into_iter().find(|p| p.info().id == id)
}
