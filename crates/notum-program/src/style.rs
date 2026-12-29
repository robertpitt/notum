//! Lexical style declarations. Validate defaults against the same option
//! vocabulary as direct calls. Local options always take precedence.
use crate::{Error, Result, theme::Theme};
use notum_expr::Unit;
use notum_schema::{CommandSpec, visual_field};
use std::{borrow::Cow, collections::BTreeMap, ops::Range, rc::Rc};

pub(super) type Fields = BTreeMap<String, String>;
type Defaults<'a> = BTreeMap<&'a str, Cow<'a, str>>;

// Only size is relative to its inherited value. Other em lengths are relative
// to the final font size, which the parser knows after applying role defaults.
fn scale_size(base: &str, value: &str) -> Option<String> {
    let (factor, Unit::Em) = Unit::split(value)? else {
        return None;
    };
    let (size, unit) = Unit::split(base)?;
    let size = size.parse::<f64>().ok()? * factor.parse::<f64>().ok()?;
    Some(format!("{size}{}", unit.suffix()))
}

fn set_field(fields: &mut Fields, key: &str, value: &str) {
    if key == "size"
        && let Some(base) = fields.get_mut(key)
        && let Some(size) = scale_size(base, value)
    {
        *base = size;
    } else {
        fields.insert(key.into(), value.into());
    }
}

// A preset replaces the whole custom sheet. Keep orientation and margins,
// and let the parser reject dimensions written alongside the preset itself.
fn replace_custom_sheet(defaults: &mut Defaults<'_>, paper: Option<&str>) {
    if paper.is_some_and(|name| name != "custom")
        && defaults.get("paper").is_some_and(|v| v == "custom")
    {
        defaults.remove("width");
        defaults.remove("height");
    }
}

#[derive(Clone)]
struct Rule {
    target: String,
    fields: Fields,
    paragraph: Option<Rc<Rule>>,
    implicit: bool,
    themed_paragraph: std::cell::OnceCell<String>,
}

#[derive(Default, Clone)]
pub(crate) struct Styles {
    scopes: Vec<BTreeMap<String, Rc<Rule>>>,
    default_paragraph: Option<Rc<Rule>>,
    theme: Option<Rc<Theme>>,
    pub(super) layer: Rc<Fields>,
    // Targeted styles in @with remain local to their command kind.
    targeted: Rc<BTreeMap<String, Fields>>,
    implicit: bool,
}

pub(super) fn identifier(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
}

pub(super) fn declaration_name(header: &str) -> &str {
    header
        .split_once(':')
        .filter(|(key, _)| key.trim() == "name")
        .map_or(header, |(_, name)| name)
        .trim()
}

pub(super) fn parts(text: &str, body: bool) -> impl Iterator<Item = &str> {
    notum_syntax::program::fields(text, body).map(str::trim)
}

/// Declaration arguments name rules and commands, never value bindings.
struct Declaration<'a> {
    name: &'a str,
    target: Option<&'a str>,
    parent: Option<&'a str>,
}

impl<'a> Declaration<'a> {
    fn parse(kind: &str, header: &'a str) -> std::result::Result<Self, String> {
        let (mut name, mut target, mut parent) = (None, None, None);
        for (i, part) in parts(header, false).enumerate() {
            let (key, value) = match part.split_once(':') {
                Some((k, v)) => (k.trim(), v.trim()),
                None if i == 0 => ("name", part),
                None => return Err(format!("expected a named argument in @{kind}")),
            };
            let slot = match key {
                "name" => &mut name,
                "for" if kind == "style" => &mut target,
                "extends" => &mut parent,
                _ => return Err(format!("unknown @{kind} argument {key}")),
            };
            if !identifier(value) {
                return Err(format!("expected an identifier for @{kind} {key}"));
            }
            if slot.replace(value).is_some() {
                return Err(format!("duplicate @{kind} argument {key}"));
            }
        }
        let name = name
            .filter(|s| !matches!(*s, "article" | "article-v1"))
            .ok_or_else(|| format!("expected a new @{kind} name"))?;
        Ok(Self {
            name,
            target,
            parent,
        })
    }
}

impl Rule {
    /// A reusable rule becomes concrete when selected or when a child
    /// restricts its target. Both paths must check the same properties.
    fn check_visuals(&self, spec: &CommandSpec, at: &Range<usize>) -> Result<()> {
        for (key, value) in &self.fields {
            let name = spec.name;
            let field = spec
                .option(key)
                .filter(|a| a.position.is_none())
                .ok_or_else(|| {
                    Error::new(
                        at.clone(),
                        format!("style property {key} does not apply to @{name}"),
                    )
                })?;
            field
                .validate(value)
                .map_err(|e| Error::new(at.clone(), format!("@{name}.{key} {e}")))?;
        }
        Ok(())
    }
}

impl Styles {
    pub(crate) fn push(&mut self) {
        self.scopes.push(BTreeMap::new());
    }
    pub(crate) fn pop(&mut self) {
        self.scopes.pop();
    }
    fn get(&self, name: &str) -> Option<&Rc<Rule>> {
        self.scopes.iter().rev().find_map(|scope| scope.get(name))
    }

    pub(super) fn is_page(&self, name: &str) -> bool {
        self.get(name)
            .is_some_and(|r| matches!(r.target.as_str(), "page" | "master"))
    }

    pub(super) fn master(&self, name: &str, at: Range<usize>) -> Result<&Fields> {
        self.get(name)
            .filter(|r| matches!(r.target.as_str(), "master" | "page"))
            .map(|r| &r.fields)
            .ok_or_else(|| Error::new(at, format!("unknown page master {name}")))
    }

    pub(crate) fn declare(
        &mut self,
        kind: &str,
        header: &str,
        body: &str,
        env: &mut crate::arguments::Arguments<'_>,
        span: Range<usize>,
    ) -> Result<()> {
        let fail = |message: String| Error::new(span.clone(), message);
        if self.scopes.iter().map(BTreeMap::len).sum::<usize>() >= 256 || body.len() > 16384 {
            return Err(fail(
                "at most 256 visible styles, templates or masters, 16 KiB per rule".into(),
            ));
        }
        let Declaration {
            name,
            target,
            parent,
        } = Declaration::parse(kind, header).map_err(&fail)?;
        let template = kind == "template";
        let master = kind == "master";
        let legacy = (template || target == Some("page"))
            && matches!(parent, Some("article" | "article-v1"));
        let parent = parent
            .filter(|_| !legacy)
            .map(|id| {
                self.get(id)
                    .ok_or_else(|| fail(format!("unknown parent {kind} {id}")))
            })
            .transpose()?;
        let target = match kind {
            "template" => "page",
            "master" => "master",
            _ => target
                .or_else(|| parent.map(|p| p.target.as_str()))
                .unwrap_or("*"),
        };
        let template = template || kind == "style" && target == "page";
        if (target == "master") != master
            || parent.is_some_and(|p| p.target != target && !(kind == "style" && p.target == "*"))
        {
            return Err(fail(
                "inherited rules must have the same target command".into(),
            ));
        }
        let mut rule = Rule {
            target: target.into(),
            implicit: kind == "style",
            fields: parent
                .filter(|_| !master)
                .map(|p| p.fields.clone())
                .unwrap_or_default(),
            paragraph: parent.and_then(|p| p.paragraph.clone()),
            themed_paragraph: Default::default(),
        };
        if target == "*" {
            if !body.trim().is_empty() || parent.is_none() {
                for (key, value) in self.visuals(body, true, env, &span)?.0 {
                    set_field(&mut rule.fields, &key, &value);
                }
            }
            return self.insert(kind, name, rule, span);
        }
        let spec = notum_schema::command(if master { "pagebreak" } else { target })
            .filter(|s| s.option("style").is_some() || template || master)
            .filter(|s| !matches!(s.name, "bibliography" | "with"))
            .ok_or_else(|| fail(format!("styles are not supported on @{target}")))?;
        if let Some(base) = parent.filter(|p| p.target == "*") {
            base.check_visuals(spec, &span)?;
        }
        if legacy {
            rule.fields.insert("template".into(), "article-v1".into());
        }
        let mut seen = std::collections::BTreeSet::new();
        for entry in parts(body, true).filter(|s| !s.is_empty()) {
            let (k, v) = entry
                .split_once(':')
                .ok_or_else(|| fail("expected option: value in style".into()))?;
            let (k, v) = (k.trim(), v.trim());
            let geometry =
                template && matches!(k, "widths" | "regions" | "columns" | "gap" | "balance");
            let normalized = crate::options::property(
                if geometry { "master" } else { target },
                k,
                v,
                env,
                &span,
            )?;
            let v = normalized.as_ref();
            if !seen.insert(k) {
                return Err(fail(format!("duplicate property {k} in {name}")));
            }
            if template && k == "paragraph" {
                let base = self
                    .get(v)
                    .filter(|p| matches!(p.target.as_str(), "paragraph" | "*"))
                    .ok_or_else(|| fail(format!("unknown paragraph style {v}")))?;
                if base.target == "*" {
                    base.check_visuals(notum_schema::command("paragraph").unwrap(), &span)?;
                }
                rule.paragraph = Some(base.clone());
                continue;
            }
            if (master || geometry) && matches!(k, "regions" | "widths") {
                // Validate these together with the inherited column count below.
                rule.fields.insert(k.into(), v.into());
                continue;
            }
            let owner = if geometry {
                notum_schema::command("pagebreak").unwrap()
            } else {
                spec
            };
            let arg = owner
                .option(k)
                .filter(|_| {
                    !matches!(
                        k,
                        "style"
                            | "template"
                            | "master"
                            | "id"
                            | "data"
                            | "alt"
                            | "caption"
                            | "source"
                    )
                })
                .ok_or_else(|| fail(format!("unknown or non-style property {k} for @{target}")))?;
            arg.validate(v)
                .map_err(|e| fail(format!("{name}.{k} {e}")))?;
            if k == "paper" && v != "custom" && rule.fields.get(k).is_some_and(|s| s == "custom") {
                for axis in ["width", "height"] {
                    if !seen.contains(axis) {
                        rule.fields.remove(axis);
                    }
                }
            }
            set_field(&mut rule.fields, k, v);
        }
        if master && let Some(base) = parent {
            crate::master::inherit(&mut rule.fields, &base.fields);
        }
        if master || template {
            crate::grid::validate_master(&rule.fields, span.clone())?;
        }
        self.insert(kind, name, rule, span)
    }

    fn insert(&mut self, kind: &str, name: &str, rule: Rule, span: Range<usize>) -> Result<()> {
        if rule.fields.values().map(String::len).sum::<usize>() > 16384 {
            return Err(Error::new(span, "inherited properties exceed 16 KiB"));
        }
        if self.scopes.is_empty() {
            self.push();
        }
        let scope = self.scopes.last_mut().unwrap();
        if scope.contains_key(name) {
            return Err(Error::new(span, format!("duplicate {kind} {name}")));
        }
        scope.insert(name.into(), Rc::new(rule));
        Ok(())
    }

    pub(crate) fn theme(
        &mut self,
        body: &str,
        env: &mut crate::arguments::Arguments<'_>,
        origin: impl Fn(&str) -> Range<usize>,
    ) -> Result<()> {
        if self.theme.is_some() {
            return Err(Error::new(origin(""), "only one @theme is allowed"));
        }
        self.theme = Some(Rc::new(Theme::read(body, env, &origin)?));
        Ok(())
    }

    pub(super) fn defaults(&self, path: &str) -> Option<&Fields> {
        self.theme.as_ref()?.get(path)
    }

    pub(crate) fn implicit(&self) -> bool {
        self.implicit
            && self
                .default_paragraph
                .as_ref()
                .is_some_and(|r| !r.fields.is_empty())
            || self.defaults("paragraph").is_some()
            || self
                .targeted
                .get("paragraph")
                .is_some_and(|m| !m.is_empty())
            || self.layer.keys().any(|k| {
                notum_schema::command("paragraph")
                    .unwrap()
                    .option(k)
                    .is_some()
            })
    }

    /// Resolve an explicit list in order. Later rules override earlier ones,
    /// while a field written locally on the command always wins.
    fn selected(&self, value: &str, at: &Range<usize>) -> Result<Vec<Rc<Rule>>> {
        let ids = value
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .unwrap_or(value);
        let mut rules = vec![];
        let mut bytes = 0;
        for name in ids.split(',').map(str::trim) {
            if !identifier(name) || rules.len() >= 32 {
                return Err(Error::new(at.clone(), "expected one to 32 style names"));
            }
            let rule = self
                .get(name)
                .ok_or_else(|| Error::new(at.clone(), format!("unknown style {name}")))?;
            bytes += rule.fields.values().map(String::len).sum::<usize>();
            if bytes > 65536 {
                return Err(Error::new(at.clone(), "style list exceeds 64 KiB"));
            }
            rules.push(rule.clone());
        }
        Ok(rules)
    }

    /// Untyped styles and lexical defaults use the same visual vocabulary.
    fn visuals(
        &self,
        source: &str,
        body: bool,
        env: &mut crate::arguments::Arguments<'_>,
        at: &Range<usize>,
    ) -> Result<(Fields, Vec<Rc<Rule>>)> {
        let fail = |e: String| Error::new(at.clone(), e);
        let mut local = Fields::new();
        let mut selected = None;
        for part in parts(source, body).filter(|s| !s.is_empty()) {
            let (key, value) = part
                .split_once(':')
                .ok_or_else(|| fail("expected property: value".into()))?;
            let (key, value) = (key.trim(), value.trim());
            if !body && key == "style" {
                if selected.replace(value).is_some() {
                    return Err(fail("duplicate style".into()));
                }
                continue;
            }
            let field =
                visual_field(key).ok_or_else(|| fail(format!("unknown visual property {key}")))?;
            let value = crate::theme::property(field, value, env, at)?;
            if local.insert(key.to_owned(), value).is_some() {
                return Err(fail(format!("duplicate property {key}")));
            }
        }
        let selected = selected
            .map(|value| self.selected(value, at))
            .transpose()?
            .unwrap_or_default();
        if local.is_empty() && selected.is_empty()
            || local.values().map(String::len).sum::<usize>() > 16384
        {
            return Err(fail("expected visual properties up to 16 KiB".into()));
        }
        Ok((local, selected))
    }

    fn apply_visuals(&mut self, fields: &Fields) {
        for old in Rc::make_mut(&mut self.targeted).values_mut() {
            old.retain(|key, base| {
                let Some(value) = fields.get(key) else {
                    return true;
                };
                // A relative target will already see the new multiplier via
                // the common layer. An absolute target bypasses that layer.
                if key == "size" && value.ends_with("em") {
                    if !base.ends_with("em")
                        && let Some(size) = scale_size(base, value)
                    {
                        *base = size;
                    }
                    return true;
                }
                false
            });
        }
        let layer = Rc::make_mut(&mut self.layer);
        for (key, value) in fields {
            set_field(layer, key, value);
        }
    }

    pub(crate) fn with(
        &mut self,
        args: &str,
        env: &mut crate::arguments::Arguments<'_>,
        at: Range<usize>,
    ) -> Result<()> {
        let (fields, selected) = self.visuals(args, false, env, &at)?;
        for rule in selected {
            if rule.fields.keys().any(|key| visual_field(key).is_none()) {
                return Err(Error::new(
                    at,
                    "only visual properties can be used in @with",
                ));
            }
            if rule.target == "*" {
                self.apply_visuals(&rule.fields);
            } else {
                let target = Rc::make_mut(&mut self.targeted)
                    .entry(rule.target.clone())
                    .or_default();
                for (key, value) in &rule.fields {
                    set_field(target, key, value);
                }
            }
        }
        self.apply_visuals(&fields);
        self.implicit = true;
        Ok(())
    }

    pub(super) fn wrapper(
        &self,
        name: &str,
        args: &str,
        at: Range<usize>,
    ) -> Result<Option<(Fields, String)>> {
        if !matches!(name, "draw" | "plot") || !args.contains(':') {
            return Ok(None);
        }
        let mut fields = Fields::new();
        let mut kept = Vec::new();
        for part in parts(args, false) {
            if let Some((key, value)) = part.split_once(':')
                && wrapper_property(name, key.trim())
            {
                let (key, value) = (key.trim(), value.trim());
                let arg = notum_schema::theme_role(name)
                    .and_then(|spec| spec.option(key))
                    .ok_or_else(|| {
                        Error::new(at.clone(), format!("unsupported @{name} property {key}"))
                    })?;
                arg.validate(value)
                    .map_err(|e| Error::new(at.clone(), format!("@{name}.{key} {e}")))?;
                if fields.insert(key.into(), value.into()).is_some() {
                    return Err(Error::new(at, format!("duplicate {key}")));
                }
            } else {
                kept.push(part);
            }
        }
        if fields.is_empty() {
            return Ok(None);
        }
        let mut next = (*self.layer).clone();
        next.extend(fields);
        Ok(Some((next, kept.join(", "))))
    }

    pub(crate) fn resolve(
        &mut self,
        name: &str,
        args: &str,
        at: Range<usize>,
    ) -> Result<Option<String>> {
        self.resolve_in(name, args, None, at)
    }

    // A document has one immutable theme. Without local defaults a plain
    // paragraph depends only on that theme and its selected lexical rule.
    // Store the merge on the rule itself so shadowed styles never collide.
    // Binding lookup and normalization still run at each call site.
    fn paragraph_header(&self, args: &str) -> Option<&std::cell::OnceCell<String>> {
        let theme = self.theme.as_ref()?;
        if self.default_paragraph.is_some() || !self.layer.is_empty() || !self.targeted.is_empty() {
            return None;
        }
        if args.is_empty() {
            return Some(&theme.paragraph);
        }
        let key = single_style(args)?;
        Some(&self.get(key)?.themed_paragraph)
    }

    pub(crate) fn resolve_in(
        &mut self,
        name: &str,
        args: &str,
        parent: Option<&str>,
        at: Range<usize>,
    ) -> Result<Option<String>> {
        let page = name == "page";
        let key = if page { "template" } else { "style" };
        let paragraph = name == "paragraph";
        let plain_paragraph = paragraph
            && matches!(
                parent,
                None | Some("box" | "columns" | "cell" | "region" | "subfigure")
            );
        if plain_paragraph && let Some(header) = self.paragraph_header(args).and_then(|s| s.get()) {
            return Ok(Some(header.clone()));
        }
        if self.theme.is_none()
            && self.layer.is_empty()
            && self.targeted.is_empty()
            && !(paragraph && self.default_paragraph.is_some())
            && !args.contains(key)
        {
            return Ok(None);
        }
        let Some(spec) = crate::options::catalog(name, parent) else {
            return Ok(None);
        };
        if !page && (name == "bibliography" || spec.option(key).is_none()) {
            return Ok(None);
        }
        let mut selection = None;
        let mut local_size = None;
        let mut rest = vec![];
        let mut explicit = std::collections::BTreeSet::new();
        let mut role = name;
        let mut legacy_dash = false;
        for part in parts(args, false) {
            if part.is_empty() && args.trim().is_empty() {
                continue;
            }
            if !part.starts_with(['"', '$', '('])
                && let Some((k, v)) = part.split_once(':')
            {
                let (k, v) = (k.trim(), v.trim());
                if name == "section" && k == "level" {
                    role = match v {
                        "2" => "subsection",
                        "3" => "subsubsection",
                        _ => name,
                    };
                }
                if k == key {
                    if selection.replace(v).is_some() {
                        return Err(Error::new(at, format!("duplicate {key}")));
                    }
                    legacy_dash = matches!(parent, Some("draw" | "plot"))
                        && spec.option("dash").is_some()
                        && self.get(v).is_none()
                        && matches!(v, "solid" | "dashed" | "dotted");
                    continue;
                }
                if k == "size" {
                    local_size = Some((rest.len(), v));
                }
                explicit.insert(k);
            } else if let Some(first) = spec.positional(0) {
                explicit.insert(first.name);
            }
            rest.push(part);
        }

        // Borrow inherited values until the final header is written. A page
        // selection may replace the paragraph rule for subsequent commands.
        let theme = |role: &str| self.theme.as_ref()?.get(role);
        let paragraph_rule = self.default_paragraph.clone();
        let selected;
        let mut defaults = BTreeMap::new();
        if let Some(outer @ ("draw" | "plot" | "chart" | "graph" | "group")) = parent {
            let outer = if outer == "group" { "graph" } else { outer };
            if let Some(base) = theme(outer) {
                inherit_visual(&mut defaults, base, spec, |k| wrapper_property(outer, k));
            }
            if let Some(nested) = theme(&format!("{outer}.{name}")) {
                inherit(&mut defaults, nested);
            }
        } else if let Some(base) = theme(role) {
            if page {
                // The page role can also supply the positional paper size.
                inherit(&mut defaults, base);
            } else {
                // Wrapper paint settings belong to their children.
                inherit_visual(&mut defaults, base, spec, |k| !wrapper_property(name, k));
            }
        }
        if paragraph
            && (selection.is_none() || self.implicit)
            && let Some(rule) = &paragraph_rule
        {
            inherit(&mut defaults, &rule.fields);
        }
        // Scoped prose settings leave literal source alone, so samples keep one
        // look wherever they appear. The theme and named styles set theirs.
        if name != "code" {
            inherit_visual(&mut defaults, &self.layer, spec, |k| {
                !wrapper_property(name, k)
            });
        }
        if let Some(targeted) = self.targeted.get(role) {
            inherit(&mut defaults, targeted);
        }
        if let Some(value) = selection {
            if legacy_dash {
                if explicit.contains("dash") {
                    return Err(Error::new(at, "duplicate dash and legacy style"));
                }
                // Unmodified drawing source is emitted as SVG metadata.
                if defaults.is_empty() {
                    return Ok(None);
                }
                defaults.insert("dash", Cow::Borrowed(value));
            } else if page && matches!(value, "article" | "article-v1") {
                self.default_paragraph = None;
                defaults.insert("template", Cow::Borrowed(value));
            } else {
                selected = self.selected(value, &at)?;
                for rule in &selected {
                    if rule.target == "*" {
                        rule.check_visuals(spec, &at)?;
                    } else if rule.target != name && rule.target != role {
                        return Err(Error::new(
                            at,
                            format!("style for @{} cannot be used on @{name}", rule.target),
                        ));
                    }
                    if matches!(name, "page" | "pagebreak") {
                        replace_custom_sheet(
                            &mut defaults,
                            rule.fields.get("paper").map(String::as_str),
                        );
                    }
                    if page && rule.target == "page" {
                        self.implicit = rule.implicit;
                        self.default_paragraph = rule.paragraph.clone();
                    }
                    inherit(&mut defaults, &rule.fields);
                }
            }
        }
        if defaults.is_empty() && selection.is_none() {
            return Ok(None);
        }
        if explicit.contains("paper") {
            // Normalisation puts a named paper argument in the first position.
            replace_custom_sheet(&mut defaults, rest.first().copied());
        }
        let scaled;
        if let Some((index, value)) = local_size
            && let Some(base) = defaults.get("size")
            && let Some(size) = scale_size(base, value)
        {
            scaled = format!("size: {size}");
            rest[index] = &scaled;
        }
        let mut result = rest.join(", ");
        for (k, v) in defaults {
            if explicit.contains(k)
                || page && matches!(k, "widths" | "regions" | "gap" | "columns" | "balance")
                || page
                    && self.theme.is_some()
                    && k == "template"
                    && selection.is_some_and(|v| !matches!(v, "article" | "article-v1"))
            {
                continue;
            }
            if !result.is_empty() {
                result.push_str(", ");
            }
            result.push_str(k);
            result.push_str(": ");
            result.push_str(&v);
        }
        if plain_paragraph && let Some(slot) = self.paragraph_header(args) {
            let _ = slot.set(result.clone());
        }
        Ok(Some(result))
    }
}

pub(super) fn single_style(args: &str) -> Option<&str> {
    let (key, value) = args.split_once(':')?;
    (key.trim() == "style" && identifier(value.trim())).then_some(value.trim())
}

fn inherit<'a>(
    fields: &mut Defaults<'a>,
    base: impl IntoIterator<Item = (&'a String, &'a String)>,
) {
    for (k, v) in base {
        if k == "size"
            && let Some(current) = fields.get_mut("size")
            && let Some(size) = scale_size(current, v)
        {
            *current = Cow::Owned(size);
        } else {
            fields.insert(k, Cow::Borrowed(v));
        }
    }
}

fn inherit_visual<'a>(
    fields: &mut Defaults<'a>,
    base: &'a Fields,
    spec: &CommandSpec,
    allow: impl Fn(&str) -> bool,
) {
    let applicable = base.iter().filter(|(k, v)| {
        allow(k)
            && spec.option(k).is_some_and(|arg| {
                // Each size declaration was checked on entry. Keep a composed
                // size even outside the bounds for a single declaration so
                // the parser can validate the final size after local scaling.
                arg.position.is_none() && (*k == "size" || arg.validate(v).is_ok())
            })
    });
    inherit(fields, applicable);
}

/// Wrapper settings are forwarded to compatible marks. A coordinate label or
/// a canvas command should never acquire a stroke or a series colour.
fn wrapper_property(name: &str, key: &str) -> bool {
    match name {
        "draw" => matches!(
            key,
            "stroke" | "color" | "fill" | "dash" | "opacity" | "arrows"
        ),
        "plot" => matches!(key, "color" | "thickness" | "dash"),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inheritance_overrides_and_scope() {
        let mut styles = Styles::default();
        let mut env = crate::arguments::Arguments {
            source: "",
            env: &notum_expr::Env::default(),
            work: &mut (128 << 20),
            steps: &mut 65536,
        };
        styles
            .declare("style", "note", "face: italic\nsize: 12pt", &mut env, 0..1)
            .unwrap();
        styles
            .declare("style", "lead, extends: note", "face: bold", &mut env, 0..1)
            .unwrap();
        styles
            .declare(
                "template",
                "report, extends: article-v1",
                r#"header: "A, B: C", paragraph: note, margin: 15mm"#,
                &mut env,
                0..1,
            )
            .unwrap();
        let page = styles
            .resolve("page", "A4, template: report, margin: 20mm", 0..1)
            .unwrap()
            .unwrap();
        assert_eq!(
            page,
            r#"A4, margin: 20mm, header: "A, B: C", template: article-v1"#
        );
        assert_eq!(
            styles.resolve("paragraph", "", 0..1).unwrap().unwrap(),
            "face: italic, size: 12pt"
        );
        styles.push();
        styles
            .declare("style", "lead", "size: 20pt", &mut env, 0..1)
            .unwrap();
        assert_eq!(
            styles
                .resolve("paragraph", "style: lead", 0..1)
                .unwrap()
                .unwrap(),
            "size: 20pt"
        );
        styles.pop();
        assert_eq!(
            styles
                .resolve("paragraph", "style: lead, size: 15pt", 0..1)
                .unwrap()
                .unwrap(),
            "size: 15pt, face: bold"
        );
        assert!(
            styles
                .resolve("bibliography", "style: ieee", 0..1)
                .unwrap()
                .is_none()
        );
        assert!(
            styles
                .resolve("line", "style: dotted", 0..1)
                .unwrap()
                .is_none()
        );
    }
    #[test]
    fn invalid_defaults_fail_before_use() {
        let mut env = crate::arguments::Arguments {
            source: "",
            env: &notum_expr::Env::default(),
            work: &mut (128 << 20),
            steps: &mut 65536,
        };
        for (header, body) in [
            ("bad", "size: 30mm"),
            ("missing, extends: nope", "size: 12pt"),
            ("bad", "size: 13pt, size: 22pt"),
            ("bad", "id: hidden"),
        ] {
            assert!(
                Styles::default()
                    .declare("style", header, body, &mut env, 2..9)
                    .is_err()
            );
        }
    }
}
