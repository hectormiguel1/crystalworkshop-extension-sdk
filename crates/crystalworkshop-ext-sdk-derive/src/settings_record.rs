//! `#[derive(Settings)]`: one `record(...)` of the root attribute, per save
//! (`params, store, version[, unit]`) or global (`global, params, version,
//! region, schema`).
use crate::settings::{GlobalAttr, RECORD_NEEDS, RecordAttr};
use syn::meta::ParseNestedMeta;
use syn::{DeriveInput, Error, Expr, Ident};

pub(crate) const GLOBAL_NEEDS: &str =
    "Settings: record(global) needs params, version, region and schema, and takes no store or unit";
pub(crate) const GLOBAL_ONLY: &str = "Settings: region and schema need record(global)";

const RECORD_ARGS: &[&str] = &[
    "params", "store", "version", "unit", "global", "region", "schema",
];

/// One `record(...)`: its keys read, then checked (errors span `input`).
pub(crate) fn record(meta: ParseNestedMeta<'_>, input: &DeriveInput) -> syn::Result<RecordAttr> {
    let mut params = None;
    let mut store = None;
    let mut version = None;
    let mut unit = None;
    let mut global = false;
    let mut region = None;
    let mut schema = None;
    meta.parse_nested_meta(|meta| {
        let key = meta
            .path
            .get_ident()
            .map(Ident::to_string)
            .unwrap_or_default();
        if !RECORD_ARGS.contains(&key.as_str()) {
            return Err(meta.error(format!("expected one of: {RECORD_ARGS:?}")));
        }
        match key.as_str() {
            "params" => params = Some(meta.value()?.parse::<Ident>()?),
            "store" => store = Some(meta.value()?.parse::<Ident>()?),
            "version" => version = Some(meta.value()?.parse::<Expr>()?),
            "unit" => unit = Some(meta.value()?.parse::<Expr>()?),
            "global" => global = true,
            "region" => region = Some(meta.value()?.parse::<Expr>()?),
            "schema" => schema = Some(meta.value()?.parse::<Expr>()?),
            _ => unreachable!(),
        }
        Ok(())
    })?;
    if global {
        if store.is_some() || unit.is_some() {
            return Err(Error::new_spanned(input, GLOBAL_NEEDS));
        }
        let (Some(params), Some(version), Some(region), Some(schema)) =
            (params, version, region, schema)
        else {
            return Err(Error::new_spanned(input, GLOBAL_NEEDS));
        };
        return Ok(RecordAttr {
            params,
            store: None,
            version,
            unit: None,
            global: Some(GlobalAttr { region, schema }),
        });
    }
    if region.is_some() || schema.is_some() {
        return Err(Error::new_spanned(input, GLOBAL_ONLY));
    }
    let (Some(params), Some(store), Some(version)) = (params, store, version) else {
        return Err(Error::new_spanned(input, RECORD_NEEDS));
    };
    Ok(RecordAttr {
        params,
        store: Some(store),
        version,
        unit,
        global: None,
    })
}
