//! The bounded decoder behind [`crate::manifest::parse`] and
//! [`crate::manifest::parse_all`] (private; both are re-exported from
//! [`crate::manifest`]). Every count and length is checked before it is used.
use super::*;

struct Cursor<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let end = self.at.checked_add(n).ok_or(Error::Truncated)?;
        let s = self.b.get(self.at..end).ok_or(Error::Truncated)?;
        self.at = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, Error> {
        Ok(u16::from_le_bytes(
            self.take(2)?.try_into().map_err(|_| Error::Truncated)?,
        ))
    }
    fn u32(&mut self) -> Result<u32, Error> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().map_err(|_| Error::Truncated)?,
        ))
    }
    fn i64(&mut self) -> Result<i64, Error> {
        Ok(i64::from_le_bytes(
            self.take(8)?.try_into().map_err(|_| Error::Truncated)?,
        ))
    }
    fn str(&mut self) -> Result<String, Error> {
        let n = usize::from(self.u16()?);
        if n > MAX_STR {
            return Err(Error::Limit);
        }
        String::from_utf8(self.take(n)?.to_vec()).map_err(|_| Error::Utf8)
    }
}

/// The blob at the start of `bytes` and its length.
pub fn parse(bytes: &[u8]) -> Result<(Manifest, usize), Error> {
    let head = bytes.get(..HEADER_BYTES).ok_or(Error::Truncated)?;
    if head[..8] != MAGIC {
        return Err(Error::Magic);
    }
    let format = u16::from_le_bytes([head[8], head[9]]);
    if format != FORMAT {
        return Err(Error::Format(format));
    }
    if head[10..12] != [0, 0] {
        return Err(Error::Reserved);
    }
    let total = u32::from_le_bytes([head[12], head[13], head[14], head[15]]) as usize;
    if total > MAX_BYTES {
        return Err(Error::TooLarge);
    }
    if total < HEADER_BYTES {
        return Err(Error::Length);
    }
    let blob = bytes.get(..total).ok_or(Error::Truncated)?;

    let mut c = Cursor {
        b: blob,
        at: HEADER_BYTES,
    };
    let game = c.u8()?;
    if !(1..=3).contains(&game) {
        return Err(Error::Game(game));
    }
    let scope = c.u8()?;
    if scope != SCOPE_PER_SAVE && scope != SCOPE_GLOBAL && scope != SCOPE_IN_GAME {
        return Err(Error::Scope(scope));
    }
    let settings_id = c.str()?;
    let unit = c.str()?;
    let count = usize::from(c.u8()?);
    if count > MAX_RECORDS {
        return Err(Error::Limit);
    }
    if (scope == SCOPE_IN_GAME) != (count == 0) {
        return Err(Error::Scope(scope));
    }
    let mut records = Vec::with_capacity(count);
    for i in 0..count {
        records.push(read_record(&mut c, i as u8, scope == SCOPE_GLOBAL)?);
    }

    let mut all: Vec<&FieldSpec> = Vec::new();
    for r in &records {
        all.extend(r.fields.iter());
    }
    for (i, a) in all.iter().enumerate() {
        if all[i + 1..]
            .iter()
            .any(|b| a.key.eq_ignore_ascii_case(&b.key))
        {
            return Err(Error::DuplicateKey);
        }
    }

    let n = usize::from(c.u16()?);
    if n > MAX_NODES {
        return Err(Error::Limit);
    }
    let mut nodes: Vec<Node> = Vec::with_capacity(n);
    for i in 0..n {
        let node = read_node(&mut c, i, &nodes, &records)?;
        nodes.push(node);
    }

    for (gi, node) in nodes.iter().enumerate() {
        if let Some(s) = node.switch {
            let ok = usize::from(s) > gi
                && nodes
                    .get(usize::from(s))
                    .is_some_and(|t| t.kind == KIND_CHECKBOX && t.parent == Some(gi as u16));
            if !ok {
                return Err(Error::Switch(s));
            }
        }
    }

    if c.at != total {
        return Err(Error::Trailing);
    }
    Ok((
        Manifest {
            game,
            scope,
            settings_id,
            unit,
            records,
            nodes,
        },
        total,
    ))
}

fn read_record(c: &mut Cursor<'_>, index: u8, global: bool) -> Result<Record, Error> {
    let unit = c.str()?;
    let version = c.u8()?;
    let flag_role = c.u8()?;
    let flag_default = c.u8()?;
    if version > per_save::MAX_VERSION || flag_role > ROLE_PRIVATE || flag_default > 1 {
        return Err(Error::Range);
    }
    if flag_role == ROLE_NONE && flag_default != 0 {
        return Err(Error::Range);
    }
    if unit.is_empty() {
        return Err(Error::Range);
    }
    if global && flag_role != ROLE_NONE {
        return Err(Error::Scope(SCOPE_GLOBAL));
    }
    if global && !storage::valid_id(&unit) {
        return Err(Error::Range);
    }
    let hash = c.u32()?;
    let count = usize::from(c.u16()?);
    if count > MAX_FIELDS {
        return Err(Error::Limit);
    }
    let mut fields = Vec::with_capacity(count);
    for _ in 0..count {
        let key = c.str()?;
        let default = c.i64()?;
        let min = c.i64()?;
        let max = c.i64()?;
        if key.is_empty()
            || min > max
            || default < min
            || default > max
            || max.checked_sub(min).is_none()
        {
            return Err(Error::Range);
        }
        fields.push(FieldSpec {
            key,
            default,
            min,
            max,
        });
    }
    if layout_hash(version, &fields) != hash {
        return Err(Error::LayoutHash(index));
    }
    let global = if global {
        let schema = c.u32()?;
        let encoding = c.u8()?;
        if schema == 0 || encoding != ENCODING_PACKED {
            return Err(Error::Range);
        }
        Some(GlobalRecord { schema, encoding })
    } else {
        None
    };
    Ok(Record {
        unit,
        version,
        flag_role,
        flag_default: flag_default == 1,
        layout_hash: hash,
        fields,
        global,
    })
}

fn read_node(
    c: &mut Cursor<'_>,
    index: usize,
    nodes: &[Node],
    records: &[Record],
) -> Result<Node, Error> {
    let p = c.u16()?;
    let parent = if p == NONE {
        None
    } else {
        if !((p as usize) < index && nodes[p as usize].kind == KIND_GROUP) {
            return Err(Error::Parent(p));
        }
        Some(p)
    };
    let mut depth = 1;
    let mut up = parent;
    while let Some(q) = up {
        depth += 1;
        up = nodes[usize::from(q)].parent;
    }
    if depth > MAX_DEPTH {
        return Err(Error::Depth);
    }
    let kind = c.u8()?;
    if kind > KIND_CHOICE {
        return Err(Error::Kind(kind));
    }
    let flags = c.u8()?;
    if flags & !FLAGS_KNOWN != 0 {
        return Err(Error::Flags(flags));
    }
    let field = c.str()?;
    if field.is_empty() {
        return Err(Error::Range);
    }
    let label = c.str()?;
    let help = c.str()?;

    if kind == KIND_GROUP {
        let s = c.u16()?;
        return Ok(Node {
            parent,
            kind,
            flags,
            field,
            label,
            help,
            switch: (s != NONE).then_some(s),
            value: None,
        });
    }

    let prefix = c.str()?;
    let suffix = c.str()?;
    let decimals = c.u8()?;
    let step = c.i64()?;
    let record = c.u8()?;
    let field_index = c.u16()?;
    let count = usize::from(c.u16()?);
    if decimals > 6 || step < 1 {
        return Err(Error::Range);
    }
    if count > MAX_OPTIONS {
        return Err(Error::Limit);
    }
    let mut options = Vec::with_capacity(count);
    for _ in 0..count {
        options.push(c.str()?);
    }

    let rec = records
        .get(usize::from(record))
        .ok_or(Error::Record(record))?;
    let (min, max) = if field_index == NONE {
        if rec.flag_role != ROLE_SETTING {
            return Err(Error::Field(field_index));
        }
        (0, 1)
    } else {
        let f = rec
            .fields
            .get(usize::from(field_index))
            .ok_or(Error::Field(field_index))?;
        (f.min, f.max)
    };

    match kind {
        KIND_CHECKBOX => {
            if (min, max) != (0, 1) {
                return Err(Error::Range);
            }
            if !options.is_empty() {
                return Err(Error::Options);
            }
        }
        KIND_CHOICE => {
            if min != 0 || max.checked_add(1) != Some(options.len() as i64) {
                return Err(Error::Options);
            }
        }
        _ => {
            if !options.is_empty() {
                return Err(Error::Options);
            }
        }
    }

    Ok(Node {
        parent,
        kind,
        flags,
        field,
        label,
        help,
        switch: None,
        value: Some(Value {
            prefix,
            suffix,
            decimals,
            step,
            record,
            field: (field_index != NONE).then_some(field_index),
            options,
        }),
    })
}

/// Every blob of a section, in order. Zero bytes between and after blobs (linker padding) are skipped; anything else must parse.
pub fn parse_all(section: &[u8]) -> Result<Vec<Manifest>, Error> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < section.len() {
        if section[at] == 0 {
            at += 1;
            continue;
        }
        let (m, used) = parse(&section[at..])?;
        out.push(m);
        at += used;
    }
    Ok(out)
}
