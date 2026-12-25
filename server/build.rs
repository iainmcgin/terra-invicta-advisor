//! Generates the Rust types for `snapshot.dat`, `odds.dat`, `screen.dat` and `log.dat` from `contract/`.

use std::path::PathBuf;
use std::{env, fs};

use schemars::schema::{RootSchema, Schema};
use serde_json::{Value, json};
use typify::typespace::settings::ContainerType;
use typify::{TypeSpace, TypeSpaceSettings};

/// For a field that can be missing but not null, typify writes code that needs
/// one more crate, only to refuse the null. The schema itself has refused it by
/// then: `Store::load` validates before it deserializes.
fn accept_null_in_optional_fields(root: &mut Value) {
    let accept = |record: &mut Value| {
        let required = record["required"].clone();
        let is_required = |field: &String| {
            let names = required.as_array().into_iter().flatten();
            names.into_iter().any(|name| name == field)
        };
        let properties = record["properties"].as_object_mut();
        for (_, property) in properties
            .into_iter()
            .flatten()
            .filter(|(field, _)| !is_required(field))
        {
            *property = json!({ "anyOf": [property.take(), { "type": "null" }] });
        }
    };
    let definitions = root["definitions"].as_object_mut();
    definitions
        .into_iter()
        .flat_map(|d| d.values_mut())
        .for_each(accept);
    accept(root);
}

fn main() {
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("set by cargo"));

    // The files share definitions such as `Ref`. Merging them into one set of
    // named definitions gives one Rust type for each.
    let mut definitions = std::collections::BTreeMap::<String, Schema>::new();
    for file in [
        "snapshot.schema.json",
        "odds.schema.json",
        "screen.schema.json",
        "log.schema.json",
    ] {
        let path = manifest.join("../contract").join(file);
        println!("cargo::rerun-if-changed={}", path.display());
        let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let mut json: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{file}: {e}"));
        accept_null_in_optional_fields(&mut json);
        let root: RootSchema =
            serde_json::from_value(json).unwrap_or_else(|e| panic!("{file}: {e}"));

        let title = root.schema.metadata.as_ref().and_then(|m| m.title.clone());
        let title = title.unwrap_or_else(|| panic!("{file}: the root schema needs a title"));
        let named = root
            .definitions
            .into_iter()
            .chain([(title, Schema::Object(root.schema))]);
        for (name, schema) in named {
            if let Some(previous) = definitions.insert(name.clone(), schema.clone()) {
                assert_eq!(previous, schema, "{file}: `{name}` is defined differently");
            }
        }
    }

    // BTreeMap, so that the server's answers list keys in a stable order.
    let mut settings = TypeSpaceSettings::default();
    settings.map_typespace_settings(|s| s.with_map_type(ContainerType::btree_map()));
    let mut types = TypeSpace::new(&settings);
    types
        .add_ref_types(definitions)
        .expect("typify accepts the schemas");
    let tokens = types.to_stream().expect("typify generates the types");
    let code = prettyplease::unparse(&syn::parse2(tokens).expect("typify emits Rust"));
    fs::write(out.join("contract.rs"), code).expect("OUT_DIR is writable");
}
