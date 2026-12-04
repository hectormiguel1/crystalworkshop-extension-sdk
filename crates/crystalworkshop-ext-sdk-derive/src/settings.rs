//! `#[derive(Settings)]`: parsing and local checks. Cross-tree rules are
//! `crystalworkshop_ext_sdk::derived::check`, asserted by the generated code.
use proc_macro2::{Span, TokenStream as Tokens};
use quote::{ToTokens, format_ident, quote};
use syn::{Attribute, Data, DataStruct, DeriveInput, Error, Expr, Fields, Ident, LitInt, LitStr};

pub(crate) const NOT_A_TREE: &str = "Settings: only non-generic structs with named fields";
pub(crate) const ROOT_NEEDS: &str = "Settings: #[settings(...)] needs id, unit and game";
pub(crate) const RECORD_NEEDS: &str = "Settings: record(...) needs params, store and version";
pub(crate) const BAD_ID: &str = "Settings: `id` must be 1..=64 bytes of a-z, 0-9 and -";
pub(crate) const NO_MAX: &str = "Settings: numeric fields need `max`";
pub(crate) const NO_AT: &str = "Settings: #[packed(at = N)] is required (the stored position)";
pub(crate) const FLAG_BOOL: &str = "Settings: #[packed(flag)] needs a bool field";
pub(crate) const NEEDS_LABEL: &str =
    "Settings: a shown field or a group needs #[setting(label = ...)]";
pub(crate) const STATUS_PACKED: &str = "Settings: a status field takes no #[packed]";
pub(crate) const SWITCH_BOOL: &str = "Settings: `switch` needs a shown bool field";
pub(crate) const OPTIONS_BOOL: &str = "Settings: a bool field takes no options";
pub(crate) const GROUP_ATTRS: &str =
    "Settings: a group field takes only label, help and presentation";
pub(crate) const ORDER: &str = "Settings: rows must come before nested groups";
pub(crate) const STATE_LEAF: &str = "Settings: `state` needs a shown packed field";
pub(crate) const STATE_EXCLUSIVE: &str = "Settings: `state` and `enabled_when` are exclusive";

const SETTINGS_ARGS: &[&str] = &["id", "unit", "game", "record"];
const PACKED_ARGS: &[&str] = &[
    "key",
    "default",
    "min",
    "max",
    "at",
    "record",
    "flag",
    "param",
    "on_change",
];
const SETTING_ARGS: &[&str] = &[
    "label",
    "help",
    "step",
    "prefix",
    "suffix",
    "decimals",
    "option",
    "enabled_when",
    "state",
    "presentation",
    "status",
    "switch",
];

/// A parsed struct.
pub(crate) struct Tree {
    pub ident: Ident,
    /// The visibility tokens (`syn` is built without `clone-impls`).
    pub vis: Tokens,
    pub root: Option<RootAttr>,
    pub fields: Vec<Field>,
}

/// `#[settings(...)]`.
pub(crate) struct RootAttr {
    pub id: LitStr,
    pub unit: Expr,
    pub game: Expr,
    pub records: Vec<RecordAttr>,
}

/// One `record(...)` (read by `crate::settings_record::record`).
pub(crate) struct RecordAttr {
    pub params: Ident,
    /// `None` for a global record.
    pub store: Option<Ident>,
    pub version: Expr,
    pub unit: Option<Expr>,
    /// `Some` for `record(global, region = .., schema = ..)`.
    pub global: Option<GlobalAttr>,
}

/// The keys only a global record takes.
pub(crate) struct GlobalAttr {
    pub region: Expr,
    pub schema: Expr,
}

/// One field.
pub(crate) struct Field {
    pub ident: Ident,
    /// The field type's tokens (`syn` is built without `clone-impls`).
    pub ty: Tokens,
    /// The field's `#[doc]` attributes as tokens (copied onto its static).
    pub docs: Vec<Tokens>,
    pub label: Option<LitStr>,
    pub help: Option<LitStr>,
    pub presentation: Option<Expr>,
    pub kind: FieldKind,
}

/// What a field is.
pub(crate) enum FieldKind {
    Leaf(Box<Leaf>),
    Status(Expr),
    Group,
}

/// A stored value's attributes, defaults applied.
pub(crate) struct Leaf {
    pub key: LitStr,
    pub default: Tokens,
    pub min: Tokens,
    pub max: Tokens,
    /// `None` only for the flag.
    pub at: Option<LitInt>,
    pub record: Tokens,
    pub flag: bool,
    pub param: Ident,
    pub on_change: Option<Expr>,
    pub is_bool: bool,
    pub shown: bool,
    pub step: Tokens,
    pub prefix: Option<LitStr>,
    pub suffix: Option<LitStr>,
    pub decimals: Option<LitInt>,
    pub options: Vec<LitStr>,
    pub enabled_when: Option<Expr>,
    /// `state = f`: the row's raw in-game state callback (`fn() -> u32`).
    pub state: Option<Expr>,
    pub switch: bool,
}

/// `#[derive(Settings)]` input as a [`Tree`].
pub(crate) fn parse(input: &DeriveInput) -> syn::Result<Tree> {
    let named = match &input.data {
        Data::Struct(DataStruct {
            fields: Fields::Named(named),
            ..
        }) if input.generics.params.is_empty() => named,
        _ => return Err(Error::new_spanned(input, NOT_A_TREE)),
    };

    let mut root_id = None;
    let mut root_unit = None;
    let mut root_game = None;
    let mut root_records = Vec::new();
    if input
        .attrs
        .iter()
        .any(|attr| attr.path().is_ident("settings"))
    {
        each(
            &input.attrs,
            "settings",
            SETTINGS_ARGS,
            |key, meta| match key {
                "id" => {
                    root_id = Some(meta.value()?.parse::<LitStr>()?);
                    Ok(())
                }
                "unit" => {
                    root_unit = Some(meta.value()?.parse::<Expr>()?);
                    Ok(())
                }
                "game" => {
                    root_game = Some(meta.value()?.parse::<Expr>()?);
                    Ok(())
                }
                "record" => {
                    root_records.push(crate::settings_record::record(meta, input)?);
                    Ok(())
                }
                _ => unreachable!(),
            },
        )?;
    }
    let root = match (root_id, root_unit, root_game) {
        (Some(id), Some(unit), Some(game)) => {
            let value = id.value();
            if value.is_empty()
                || value.len() > 64
                || value.bytes().any(|byte| {
                    !(byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
                })
            {
                return Err(Error::new_spanned(&id, BAD_ID));
            }
            Some(RootAttr {
                id,
                unit,
                game,
                records: root_records,
            })
        }
        _ if input
            .attrs
            .iter()
            .any(|attr| attr.path().is_ident("settings")) =>
        {
            return Err(Error::new_spanned(input, ROOT_NEEDS));
        }
        _ => None,
    };

    let mut fields = Vec::new();
    let mut seen_group = false;
    for field in &named.named {
        let ident = field.ident.clone().expect("named field");
        let docs = field
            .attrs
            .iter()
            .filter(|attr| attr.path().is_ident("doc"))
            .map(ToTokens::to_token_stream)
            .collect();

        let mut label = None;
        let mut help = None;
        let mut step = None;
        let mut prefix = None;
        let mut suffix = None;
        let mut decimals = None;
        let mut options = Vec::new();
        let mut enabled_when = None;
        let mut state = None;
        let mut presentation = None;
        let mut status = None;
        let mut switch = false;
        let has_setting = field
            .attrs
            .iter()
            .any(|attr| attr.path().is_ident("setting"));
        each(
            &field.attrs,
            "setting",
            SETTING_ARGS,
            |key, meta| match key {
                "label" => {
                    label = Some(meta.value()?.parse::<LitStr>()?);
                    Ok(())
                }
                "help" => {
                    help = Some(meta.value()?.parse::<LitStr>()?);
                    Ok(())
                }
                "step" => {
                    step = Some(meta.value()?.parse::<LitInt>()?);
                    Ok(())
                }
                "prefix" => {
                    prefix = Some(meta.value()?.parse::<LitStr>()?);
                    Ok(())
                }
                "suffix" => {
                    suffix = Some(meta.value()?.parse::<LitStr>()?);
                    Ok(())
                }
                "decimals" => {
                    decimals = Some(meta.value()?.parse::<LitInt>()?);
                    Ok(())
                }
                "option" => {
                    options.push(meta.value()?.parse::<LitStr>()?);
                    Ok(())
                }
                "enabled_when" => {
                    enabled_when = Some(meta.value()?.parse::<Expr>()?);
                    Ok(())
                }
                "state" => {
                    state = Some(meta.value()?.parse::<Expr>()?);
                    Ok(())
                }
                "presentation" => {
                    presentation = Some(meta.value()?.parse::<Expr>()?);
                    Ok(())
                }
                "status" => {
                    status = Some(meta.value()?.parse::<Expr>()?);
                    Ok(())
                }
                "switch" => {
                    switch = true;
                    Ok(())
                }
                _ => unreachable!(),
            },
        )?;

        let has_packed = field
            .attrs
            .iter()
            .any(|attr| attr.path().is_ident("packed"));
        let mut key = None;
        let mut default = None;
        let mut min = None;
        let mut max = None;
        let mut at = None;
        let mut record = None;
        let mut flag = false;
        let mut param = None;
        let mut on_change = None;
        each(
            &field.attrs,
            "packed",
            PACKED_ARGS,
            |name, meta| match name {
                "key" => {
                    key = Some(meta.value()?.parse::<LitStr>()?);
                    Ok(())
                }
                "default" => {
                    default = Some(meta.value()?.parse::<Expr>()?);
                    Ok(())
                }
                "min" => {
                    min = Some(meta.value()?.parse::<Expr>()?);
                    Ok(())
                }
                "max" => {
                    max = Some(meta.value()?.parse::<Expr>()?);
                    Ok(())
                }
                "at" => {
                    at = Some(meta.value()?.parse::<LitInt>()?);
                    Ok(())
                }
                "record" => {
                    record = Some(meta.value()?.parse::<LitInt>()?);
                    Ok(())
                }
                "flag" => {
                    flag = true;
                    Ok(())
                }
                "param" => {
                    param = Some(meta.value()?.parse::<Ident>()?);
                    Ok(())
                }
                "on_change" => {
                    on_change = Some(meta.value()?.parse::<Expr>()?);
                    Ok(())
                }
                _ => unreachable!(),
            },
        )?;

        if state.is_some() {
            if !has_packed || status.is_some() || label.is_none() {
                return Err(Error::new_spanned(field, STATE_LEAF));
            }
            if enabled_when.is_some() {
                return Err(Error::new_spanned(field, STATE_EXCLUSIVE));
            }
        }
        let kind = if let Some(status) = status {
            if has_packed {
                return Err(Error::new_spanned(field, STATUS_PACKED));
            }
            if label.is_none() {
                return Err(Error::new_spanned(field, NEEDS_LABEL));
            }
            FieldKind::Status(status)
        } else if has_packed {
            let is_bool = super::is_bool(&field.ty);
            if flag && !is_bool {
                return Err(Error::new_spanned(field, FLAG_BOOL));
            }
            if max.is_none() && !is_bool {
                return Err(Error::new_spanned(field, NO_MAX));
            }
            if at.is_none() && !flag {
                return Err(Error::new_spanned(field, NO_AT));
            }
            if !options.is_empty() && is_bool {
                return Err(Error::new_spanned(field, OPTIONS_BOOL));
            }
            let shown = label.is_some();
            if has_setting && !shown {
                return Err(Error::new_spanned(field, NEEDS_LABEL));
            }
            if switch && !(is_bool && shown) {
                return Err(Error::new_spanned(field, SWITCH_BOOL));
            }
            let min = min.map_or_else(|| quote!(0), |value| quote!(#value));
            let max = max.map_or_else(|| quote!(1), |value| quote!(#value));
            let default = default.map_or_else(|| min.clone(), |value| quote!(#value));
            let at = if flag { None } else { at };
            FieldKind::Leaf(Box::new(Leaf {
                key: key.unwrap_or_else(|| {
                    LitStr::new(&super::pascal(&ident.to_string()), Span::call_site())
                }),
                default,
                min,
                max,
                at,
                record: record
                    .map(|value| quote!(#value))
                    .unwrap_or_else(|| quote!(0)),
                flag,
                param: param.unwrap_or_else(|| upper(&ident)),
                on_change,
                is_bool,
                shown,
                step: step
                    .map(|value| quote!(#value))
                    .unwrap_or_else(|| quote!(1)),
                prefix,
                suffix,
                decimals,
                options,
                enabled_when,
                state,
                switch,
            }))
        } else {
            if label.is_none() {
                return Err(Error::new_spanned(field, NEEDS_LABEL));
            }
            if step.is_some()
                || prefix.is_some()
                || suffix.is_some()
                || decimals.is_some()
                || !options.is_empty()
                || enabled_when.is_some()
                || switch
            {
                return Err(Error::new_spanned(field, GROUP_ATTRS));
            }
            FieldKind::Group
        };

        let is_row = match &kind {
            FieldKind::Status(_) => true,
            FieldKind::Leaf(leaf) => leaf.shown,
            FieldKind::Group => false,
        };
        if seen_group && is_row {
            return Err(Error::new_spanned(field, ORDER));
        }
        if matches!(&kind, FieldKind::Group) {
            seen_group = true;
        }
        fields.push(Field {
            ident,
            ty: field.ty.to_token_stream(),
            docs,
            label,
            help,
            presentation,
            kind,
        });
    }

    Ok(Tree {
        ident: input.ident.clone(),
        vis: input.vis.to_token_stream(),
        root,
        fields,
    })
}

/// Apply `f` to every attribute named `name`, checking its nested keys.
fn each(
    attrs: &[Attribute],
    name: &str,
    allowed: &[&str],
    mut f: impl FnMut(&str, syn::meta::ParseNestedMeta<'_>) -> syn::Result<()>,
) -> syn::Result<()> {
    for attr in attrs.iter().filter(|attr| attr.path().is_ident(name)) {
        attr.parse_nested_meta(|meta| {
            let key = meta
                .path
                .get_ident()
                .map(Ident::to_string)
                .unwrap_or_default();
            if !allowed.contains(&key.as_str()) {
                return Err(meta.error(format!("expected one of: {allowed:?}")));
            }
            f(&key, meta)
        })?;
    }
    Ok(())
}

fn upper(ident: &Ident) -> Ident {
    format_ident!("{}", ident.to_string().to_uppercase())
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
