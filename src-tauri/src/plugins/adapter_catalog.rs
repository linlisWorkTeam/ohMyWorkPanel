//! 内置插件：CLI 适配器目录。
//!
//! 产品只提供内置目录，发现候选和执行使用同一组内置规格。

use std::sync::Arc;

use crate::agents::adapters::manifest::{
    candidates, catalog, resolve_adapter, AdapterCatalogItem, SpawnSpec,
};
use crate::kernel::{Context, PluginManifest, PluginRegistry};

pub const ENTRY: &str = "builtin:adapter-catalog";
pub const SERVICE_KEY: &str = "svc.adapters";
pub const PLUGIN_ID: &str = "builtin.adapter-catalog";

/// 适配器目录服务。
#[derive(Debug, Clone, Copy, Default)]
pub struct AdapterCatalog;

impl AdapterCatalog {
    /// 当前内置适配器。
    pub fn list(&self) -> Vec<AdapterCatalogItem> {
        catalog()
    }

    /// 解析一个适配器名，返回启动规格。
    pub fn resolve(&self, name: &str) -> Result<SpawnSpec, String> {
        resolve_adapter(name)
    }

    /// 内置适配器的候选可执行文件名。
    pub fn candidates(&self, name: &str) -> Result<Vec<String>, String> {
        candidates(name)
    }
}

pub fn manifest() -> PluginManifest {
    PluginManifest {
        id: PLUGIN_ID.into(),
        name: "Adapter Catalog".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        entry: ENTRY.into(),
        provides: vec![SERVICE_KEY.into()],
        inject: vec![],
        permissions: vec![],
    }
}

pub fn register(registry: &mut PluginRegistry) {
    registry.register(ENTRY, |ctx: &Context| {
        ctx.provide(SERVICE_KEY, AdapterCatalog)
            .map_err(String::from)?;
        Ok(())
    });
}

pub fn from_context(ctx: &Context) -> Option<Arc<AdapterCatalog>> {
    ctx.require(SERVICE_KEY).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kernel::{parse_manifest, start_plugins, PluginRegistry};

    #[test]
    fn manifest_matches_the_contract() {
        let raw = serde_json::to_string(&manifest()).unwrap();
        let parsed = parse_manifest(&raw).unwrap();
        assert_eq!(parsed.id, PLUGIN_ID);
        assert_eq!(parsed.entry, ENTRY);
        assert_eq!(parsed.provides, vec![SERVICE_KEY.to_string()]);
    }

    #[test]
    fn plugin_installs_the_catalog_service() {
        let mut registry = PluginRegistry::new();
        register(&mut registry);
        let ctx = Context::new();
        start_plugins(&ctx, &registry, vec![manifest()]).unwrap();

        let service = from_context(&ctx).unwrap();
        assert_eq!(service.list().len(), catalog().len());
        assert!(!service.list().is_empty());
    }

    #[test]
    fn external_adapter_roots_cannot_add_or_shadow_builtin_tools() {
        // Run the catalog in an isolated copy of the harness. Never change
        // process-wide environment variables or inspect any real adapters.
        const MARKER: &str = "catalog-checked";
        if std::env::var_os("WORKPANEL_BUILTIN_CATALOG_FIXTURE").is_some() {
            crate::reload_cli_adapter_manifests();
            let service = AdapterCatalog;
            let items = service.list();
            assert!(items.iter().all(|i| i.source == "builtin"));
            assert!(items.iter().any(|i| i.id == "mock"));
            assert!(service.resolve("acme-cli").is_err());
            assert!(service.candidates("acme-cli").is_err());
            let spec = service.resolve("cursor").unwrap();
            assert_eq!(
                spec.builtin_kind(),
                Some(crate::adapters::AdapterKind::Cursor)
            );
            assert_eq!(
                service.candidates("cursor").unwrap(),
                ["agent", "cursor-agent"]
            );
            assert_eq!(
                spec.build_args("check", None, None),
                crate::adapters::AdapterKind::Cursor.build_args("check", None, None)
            );
            println!("{MARKER}");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        for (path, id) in [("adapters", "cursor"), ("external", "acme-cli")] {
            let root = dir.path().join(path);
            std::fs::create_dir(&root).unwrap();
            let sample =
                serde_json::json!({"id":id,"executables":["unexpected"],"args":["bad","{prompt}"]});
            std::fs::write(root.join("fixture.adapter.json"), sample.to_string()).unwrap();
        }
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .current_dir(dir.path())
            .env("WORKPANEL_BUILTIN_CATALOG_FIXTURE", "1")
            .env("OHMYWORKPANEL_ROOT", dir.path())
            .env("OHMYWORKPANEL_ADAPTER_ROOTS", "external")
            .args([
                "--nocapture",
                "--exact",
                &format!(
                    "{}::external_adapter_roots_cannot_add_or_shadow_builtin_tools",
                    module_path!().split_once("::").unwrap().1
                ),
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains(MARKER));
    }

    #[test]
    fn context_without_plugin_has_no_service() {
        let ctx = Context::new();
        assert!(from_context(&ctx).is_none());
    }

    #[test]
    fn resolve_matches_the_free_function() {
        let mut registry = PluginRegistry::new();
        register(&mut registry);
        let ctx = Context::new();
        start_plugins(&ctx, &registry, vec![manifest()]).unwrap();
        let service = from_context(&ctx).unwrap();

        let via_service = format!("{:?}", service.resolve("mock").unwrap());
        let via_function = format!(
            "{:?}",
            crate::agents::adapters::manifest::resolve_adapter("mock").unwrap()
        );
        assert_eq!(via_service, via_function);

        assert!(service.resolve("no-such-adapter").is_err());
    }

    #[test]
    fn candidates_match_the_builtin_table() {
        let mut registry = PluginRegistry::new();
        register(&mut registry);
        let ctx = Context::new();
        start_plugins(&ctx, &registry, vec![manifest()]).unwrap();
        let service = from_context(&ctx).unwrap();

        let via_service = service.candidates("cursor").unwrap();
        let via_function = crate::agents::adapters::manifest::candidates("cursor").unwrap();
        assert_eq!(via_service, via_function);
        assert!(!via_service.is_empty());
        assert!(service.candidates("no-such-adapter").is_err());
    }
}
