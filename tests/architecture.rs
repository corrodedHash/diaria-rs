#![allow(
    clippy::disallowed_methods,
    reason = "architecture test reads repository source files from disk"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use syn::visit::{self, Visit};
use syn::{
    AttrStyle, Attribute, Expr, ExprCall, ExprMatch, ImplItem, Item, ItemMod, Pat, ReturnType,
    Type, UseTree, Visibility,
};

const CONCRETE_ADAPTERS: &[&str] = &[
    "RealUserOutput",
    "RealFileSystem",
    "RealGitRunner",
    "RealDialogueEditor",
    "RealEntrySelector",
    "SystemEnvironment",
    "SystemClock",
    "TerminalPasswordService",
    "DiariaFsRepository",
    "FsKeyManager",
];

fn adapter_names() -> BTreeSet<String> {
    CONCRETE_ADAPTERS
        .iter()
        .map(|name| (*name).to_string())
        .collect()
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            collect_rs_files(&path, out)?;
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
    Ok(())
}

fn parse_source(source: &str) -> Result<syn::File, Box<dyn std::error::Error>> {
    Ok(syn::parse_str(source)?)
}

fn parse_file(path: &Path) -> Result<syn::File, Box<dyn std::error::Error>> {
    let source = std::fs::read_to_string(path)?;
    parse_source(&source)
}

fn attr_is_cfg_test(attr: &Attribute) -> bool {
    if !attr.path().is_ident("cfg") {
        return false;
    }
    let syn::Meta::List(list) = &attr.meta else {
        return false;
    };
    list.tokens
        .to_string()
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .any(|word| word == "test")
}

fn has_cfg_test(attrs: &[Attribute]) -> bool {
    attrs.iter().any(attr_is_cfg_test)
}

fn item_attrs(item: &Item) -> &[Attribute] {
    match item {
        Item::Const(inner) => &inner.attrs,
        Item::Enum(inner) => &inner.attrs,
        Item::ExternCrate(inner) => &inner.attrs,
        Item::Fn(inner) => &inner.attrs,
        Item::ForeignMod(inner) => &inner.attrs,
        Item::Impl(inner) => &inner.attrs,
        Item::Macro(inner) => &inner.attrs,
        Item::Mod(inner) => &inner.attrs,
        Item::Static(inner) => &inner.attrs,
        Item::Struct(inner) => &inner.attrs,
        Item::Trait(inner) => &inner.attrs,
        Item::TraitAlias(inner) => &inner.attrs,
        Item::Type(inner) => &inner.attrs,
        Item::Union(inner) => &inner.attrs,
        Item::Use(inner) => &inner.attrs,
        _ => &[],
    }
}

fn path_to_string(path: &syn::Path) -> String {
    path.segments
        .iter()
        .map(|segment| segment.ident.to_string())
        .collect::<Vec<_>>()
        .join("::")
}

struct ProductionVisitor<'a> {
    adapters: &'a BTreeSet<String>,
    violations: Vec<String>,
}

impl<'ast> Visit<'ast> for ProductionVisitor<'_> {
    fn visit_item(&mut self, item: &'ast Item) {
        if has_cfg_test(item_attrs(item)) {
            return;
        }
        visit::visit_item(self, item);
    }

    fn visit_attribute(&mut self, attr: &'ast Attribute) {
        if matches!(attr.style, AttrStyle::Inner(_)) {
            let path = path_to_string(attr.path());
            self.violations.push(format!(
                "module-level inner attribute `#![{path}]` in production code"
            ));
        }
        visit::visit_attribute(self, attr);
    }

    fn visit_ident(&mut self, ident: &'ast syn::Ident) {
        let name = ident.to_string();
        if self.adapters.contains(&name) {
            self.violations.push(format!(
                "production code references concrete adapter `{name}`"
            ));
        }
    }
}

fn scan_production(file: &syn::File, adapters: &BTreeSet<String>) -> Vec<String> {
    let mut visitor = ProductionVisitor {
        adapters,
        violations: Vec::new(),
    };
    visitor.visit_file(file);
    visitor.violations
}

const fn is_public(vis: &Visibility) -> bool {
    matches!(vis, Visibility::Public(_))
}

fn type_last_ident(ty: &Type) -> Option<String> {
    let Type::Path(type_path) = ty else {
        return None;
    };
    type_path
        .path
        .segments
        .last()
        .map(|segment| segment.ident.to_string())
}

fn pascal_case(name: &str) -> String {
    name.split('_')
        .map(|part| {
            let mut chars = part.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(chars).collect::<String>()
            })
        })
        .collect()
}

fn item_has_test_attr(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| attr.path().is_ident("test"))
}

fn contains_test_function(items: &[Item]) -> bool {
    items.iter().any(|item| match item {
        Item::Fn(func) => item_has_test_attr(&func.attrs),
        Item::Mod(module) => module
            .content
            .as_ref()
            .is_some_and(|(_, nested)| contains_test_function(nested)),
        _ => false,
    })
}

fn find_test_module(file: &syn::File) -> Option<&ItemMod> {
    file.items.iter().find_map(|item| match item {
        Item::Mod(module) if module.ident == "tests" && has_cfg_test(&module.attrs) => Some(module),
        _ => None,
    })
}

fn registered_command_modules(registry: &syn::File) -> Vec<String> {
    registry
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Mod(module) if module.content.is_none() => Some(module.ident.to_string()),
            _ => None,
        })
        .collect()
}

fn command_path(manifest_dir: &Path, name: &str) -> PathBuf {
    let file_candidate = manifest_dir.join(format!("src/commands/{name}.rs"));
    if file_candidate.is_file() {
        file_candidate
    } else {
        manifest_dir.join(format!("src/commands/{name}/mod.rs"))
    }
}

struct UseBinding {
    path: Vec<String>,
    alias: Option<String>,
    public: bool,
}

fn flatten_use_tree(
    tree: &UseTree,
    prefix: &mut Vec<String>,
    public: bool,
    out: &mut Vec<UseBinding>,
) {
    match tree {
        UseTree::Path(path) => {
            prefix.push(path.ident.to_string());
            flatten_use_tree(&path.tree, prefix, public, out);
            prefix.pop();
        }
        UseTree::Name(name) => {
            let mut path = prefix.clone();
            path.push(name.ident.to_string());
            out.push(UseBinding {
                path,
                alias: None,
                public,
            });
        }
        UseTree::Rename(rename) => {
            let mut path = prefix.clone();
            path.push(rename.ident.to_string());
            out.push(UseBinding {
                path,
                alias: Some(rename.rename.to_string()),
                public,
            });
        }
        UseTree::Glob(_) => {}
        UseTree::Group(group) => {
            for item in &group.items {
                flatten_use_tree(item, prefix, public, out);
            }
        }
    }
}

fn collect_use_bindings(file: &syn::File) -> Vec<UseBinding> {
    let mut bindings = Vec::new();
    for item in &file.items {
        if let Item::Use(use_item) = item {
            let public = is_public(&use_item.vis);
            let mut prefix = Vec::new();
            flatten_use_tree(&use_item.tree, &mut prefix, public, &mut bindings);
        }
    }
    bindings
}

fn collect_di_factories(file: &syn::File) -> BTreeMap<String, String> {
    let mut factories = BTreeMap::new();
    for item in &file.items {
        let Item::Impl(impl_block) = item else {
            continue;
        };
        if type_last_ident(&impl_block.self_ty).as_deref() != Some("Di") {
            continue;
        }
        for impl_item in &impl_block.items {
            let ImplItem::Fn(method) = impl_item else {
                continue;
            };
            if !is_public(&method.vis) {
                continue;
            }
            if let ReturnType::Type(_, ty) = &method.sig.output
                && let Some(return_type) = type_last_ident(ty)
            {
                factories.insert(method.sig.ident.to_string(), return_type);
            }
        }
    }
    factories
}

fn collect_command_variants(file: &syn::File) -> Option<BTreeSet<String>> {
    file.items.iter().find_map(|item| match item {
        Item::Enum(enum_item) if enum_item.ident == "Commands" => Some(
            enum_item
                .variants
                .iter()
                .map(|variant| variant.ident.to_string())
                .collect(),
        ),
        _ => None,
    })
}

fn path_last_if_commands(path: &syn::Path) -> Option<String> {
    if path.segments.len() < 2 {
        return None;
    }
    let first = path.segments.first()?.ident.to_string();
    let last = path.segments.last()?.ident.to_string();
    (first == "Commands").then_some(last)
}

fn command_pat_variant(pat: &Pat) -> Option<String> {
    match pat {
        Pat::Path(path) => path_last_if_commands(&path.path),
        Pat::Struct(item) => path_last_if_commands(&item.path),
        Pat::TupleStruct(item) => path_last_if_commands(&item.path),
        _ => None,
    }
}

#[derive(Default)]
struct FactoryCallCollector {
    factories: BTreeSet<String>,
}

impl<'ast> Visit<'ast> for FactoryCallCollector {
    fn visit_expr_call(&mut self, call: &'ast ExprCall) {
        if let Expr::Path(path) = &*call.func
            && path.qself.is_none()
            && path.path.leading_colon.is_none()
        {
            let mut segments = path.path.segments.iter();
            if let (Some(first), Some(second), None) =
                (segments.next(), segments.next(), segments.next())
                && first.ident == "Di"
            {
                self.factories.insert(second.ident.to_string());
            }
        }
        visit::visit_expr_call(self, call);
    }
}

#[derive(Default)]
struct DispatchCollector {
    arms: BTreeMap<String, BTreeSet<String>>,
}

impl<'ast> Visit<'ast> for DispatchCollector {
    fn visit_expr_match(&mut self, node: &'ast ExprMatch) {
        for arm in &node.arms {
            if let Some(variant) = command_pat_variant(&arm.pat) {
                let mut calls = FactoryCallCollector::default();
                calls.visit_expr(&arm.body);
                self.arms
                    .entry(variant)
                    .or_default()
                    .extend(calls.factories);
            }
        }
        visit::visit_expr_match(self, node);
    }
}

fn collect_dispatch_arms(file: &syn::File) -> BTreeMap<String, BTreeSet<String>> {
    let mut collector = DispatchCollector::default();
    collector.visit_file(file);
    collector.arms
}

#[test]
fn production_scanner_ignores_tests_and_non_code_text() -> Result<(), Box<dyn std::error::Error>> {
    let adapters = adapter_names();
    let file = parse_source(
        r#"
        // DiariaFsRepository in a comment is not production code
        use crate::entry::repository::DiariaFsRepository;
        const NAME: &str = "FsKeyManager";
        #[cfg(test)]
        mod tests {
            #![allow(clippy::unwrap_used, reason = "test")]
            use crate::util::clock::SystemClock;
            fn helper() {}
        }
        "#,
    )?;
    let violations = scan_production(&file, &adapters);
    assert_eq!(violations.len(), 1, "got {violations:?}");
    assert!(
        violations
            .iter()
            .any(|violation| violation.contains("DiariaFsRepository"))
    );
    Ok(())
}

#[test]
fn production_scanner_detects_inner_attributes() -> Result<(), Box<dyn std::error::Error>> {
    let file = parse_source("#![allow(clippy::unwrap_used, reason = \"test\")]\nfn f() {}\n")?;
    let violations = scan_production(&file, &BTreeSet::new());
    assert!(
        violations
            .iter()
            .any(|violation| violation.contains("inner attribute")),
        "got {violations:?}"
    );
    Ok(())
}

#[test]
fn commands_do_not_reference_concrete_adapters_or_add_inner_attributes()
-> Result<(), Box<dyn std::error::Error>> {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let commands_dir = manifest_dir.join("src/commands");
    let mut files = Vec::new();
    collect_rs_files(&commands_dir, &mut files)?;
    assert!(!files.is_empty(), "expected command source files");

    let adapters = adapter_names();
    for file in files {
        let parsed = parse_file(&file)?;
        let relative = file.strip_prefix(manifest_dir)?.display().to_string();
        let violations = scan_production(&parsed, &adapters);
        assert!(
            violations.is_empty(),
            "{relative}: {}",
            violations.join("; ")
        );
    }

    Ok(())
}

#[test]
fn every_command_has_the_standard_shape_and_unit_tests() -> Result<(), Box<dyn std::error::Error>> {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let registry = parse_file(&manifest_dir.join("src/commands.rs"))?;
    let command_names = registered_command_modules(&registry);
    assert!(!command_names.is_empty(), "expected registered commands");

    for name in command_names {
        let path = command_path(manifest_dir, &name);
        assert!(
            path.is_file(),
            "registered command `{name}` has no source file at {}",
            path.display()
        );
        let file = parse_file(&path)?;

        let has_command_struct = file.items.iter().any(|item| {
            !has_cfg_test(item_attrs(item))
                && matches!(
                    item,
                    Item::Struct(item_struct)
                        if item_struct.ident == "Command"
                            && is_public(&item_struct.vis)
                )
        });
        assert!(
            has_command_struct,
            "{} must define `pub struct Command`",
            path.display()
        );

        let mut has_new = false;
        let mut has_execute = false;
        for item in &file.items {
            if has_cfg_test(item_attrs(item)) {
                continue;
            }
            let Item::Impl(impl_block) = item else {
                continue;
            };
            if type_last_ident(&impl_block.self_ty).as_deref() != Some("Command") {
                continue;
            }
            for impl_item in &impl_block.items {
                let ImplItem::Fn(method) = impl_item else {
                    continue;
                };
                if !is_public(&method.vis) {
                    continue;
                }
                match method.sig.ident.to_string().as_str() {
                    "new" => has_new = true,
                    "execute" => has_execute = true,
                    _ => {}
                }
            }
        }
        assert!(has_new, "{} must define `pub fn new(...)`", path.display());
        assert!(
            has_execute,
            "{} must define `pub fn execute(...)`",
            path.display()
        );

        let test_module = find_test_module(&file);
        assert!(
            test_module.is_some(),
            "{} must include inline `#[cfg(test)] mod tests`",
            path.display()
        );
        if let Some(module) = test_module {
            let content = module.content.as_ref();
            assert!(
                content.is_some(),
                "{} test module must be inline",
                path.display()
            );
            if let Some((_, items)) = content {
                assert!(
                    contains_test_function(items),
                    "{} test module must contain at least one `#[test]` function",
                    path.display()
                );
            }
        }
    }

    Ok(())
}

#[test]
fn every_command_is_registered_in_commands_di_and_main() -> Result<(), Box<dyn std::error::Error>> {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let registry = parse_file(&manifest_dir.join("src/commands.rs"))?;
    let command_names = registered_command_modules(&registry);
    assert!(!command_names.is_empty(), "expected registered commands");

    let use_bindings = collect_use_bindings(&registry);
    let di_file = parse_file(&manifest_dir.join("src/di.rs"))?;
    let di_factories = collect_di_factories(&di_file);
    let main_file = parse_file(&manifest_dir.join("src/main.rs"))?;
    let variants =
        collect_command_variants(&main_file).ok_or("src/main.rs must declare a `Commands` enum")?;
    let dispatch_arms = collect_dispatch_arms(&main_file);

    for name in &command_names {
        let expected_alias = format!("Cmd{}", pascal_case(name));
        let has_reexport = use_bindings.iter().any(|binding| {
            binding.public
                && binding.alias.as_deref() == Some(expected_alias.as_str())
                && binding.path == [name.clone(), "Command".to_string()]
        });
        assert!(
            has_reexport,
            "src/commands.rs must re-export `{name}::Command as {expected_alias}`"
        );

        let factory = di_factories.get(name);
        assert!(factory.is_some(), "src/di.rs must define `pub fn {name}()`");
        if let Some(return_type) = factory {
            assert_eq!(
                return_type, &expected_alias,
                "src/di.rs `{name}()` must return `{expected_alias}`"
            );
        }

        let expected_variant = pascal_case(name);
        assert!(
            variants.contains(&expected_variant),
            "src/main.rs `Commands` enum must include `{expected_variant}`"
        );
        let arm_factories = dispatch_arms.get(&expected_variant);
        assert!(
            arm_factories.is_some(),
            "src/main.rs must dispatch `Commands::{expected_variant}`"
        );
        if let Some(factories) = arm_factories {
            assert!(
                factories.contains(name),
                "src/main.rs `Commands::{expected_variant}` arm must call `Di::{name}()`"
            );
        }
    }

    for variant in &variants {
        assert!(
            command_names
                .iter()
                .any(|name| pascal_case(name) == *variant),
            "src/main.rs `Commands::{variant}` has no matching module in src/commands.rs"
        );
    }

    Ok(())
}
