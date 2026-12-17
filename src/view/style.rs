use super::{Props, Scalar, source::Cursor};
use anyhow::Result;
use std::collections::BTreeMap;

pub(super) fn is_style(name: &str) -> bool {
    matches!(
        name,
        "x" | "y"
            | "width"
            | "height"
            | "gap"
            | "background"
            | "fill"
            | "color"
            | "endColor"
            | "stroke"
            | "strokeWidth"
            | "radius"
            | "align"
            | "fontFamily"
            | "fontSize"
            | "weight"
    )
}

fn property(name: &str) -> &str {
    match name {
        "left" => "x",
        "top" => "y",
        "end-color" => "endColor",
        "stroke-width" => "strokeWidth",
        "border-radius" => "radius",
        "font-weight" => "weight",
        "font-size" => "fontSize",
        "font-family" => "fontFamily",
        "text-align" => "align",
        "background-color" => "background",
        _ => name,
    }
}

// All selectors have equal specificity. Keep only the last assignment
// of each property per class, along with its position in source order.
#[derive(Default)]
pub(super) struct Sheet {
    classes: BTreeMap<String, BTreeMap<String, (usize, Scalar)>>,
    order: usize,
}

impl Sheet {
    pub fn parse(&mut self, mut css: Cursor<'_>) -> Result<()> {
        loop {
            css.skip()?;
            if css.rest().is_empty() {
                return Ok(());
            }
            if !css.eat(".") {
                return Err(css.error("expected a local .class selector"));
            }
            let class = self.classes.entry(css.name()?.to_owned()).or_default();
            css.skip()?;
            css.expect("{")?;
            loop {
                css.skip()?;
                if css.eat("}") {
                    break;
                }
                let at = css;
                let key = property(css.name()?);
                if !is_style(key) {
                    return Err(at.error(format!("unsupported native style {key}")));
                }
                css.skip()?;
                css.expect(":")?;
                css.skip()?;
                let value = if css.rest().starts_with(['\'', '"']) {
                    Scalar::Text(css.quoted()?.into())
                } else {
                    let n = css
                        .rest()
                        .find([';', '}'])
                        .ok_or_else(|| css.error("unterminated CSS rule"))?;
                    let value = css.rest()[..n].trim_end();
                    css.pos += n;
                    if matches!(
                        key,
                        "weight"
                            | "fontSize"
                            | "radius"
                            | "strokeWidth"
                            | "width"
                            | "height"
                            | "x"
                            | "y"
                            | "gap"
                    ) {
                        let number = match (key, value) {
                            ("weight", "bold") => 700.,
                            ("weight", "normal") => 400.,
                            _ => value
                                .strip_suffix("px")
                                .unwrap_or(value)
                                .parse::<f64>()
                                .ok()
                                .filter(|x| x.is_finite())
                                .ok_or_else(|| {
                                    at.error(format!("{key} requires a number or px length"))
                                })?,
                        };
                        Scalar::Number(number)
                    } else {
                        Scalar::Text(value.into())
                    }
                };
                super::schema::check_value(at, key, &value)?;
                self.order += 1;
                class.insert(key.into(), (self.order, value));
                css.skip()?;
                if css.eat("}") {
                    break;
                }
                css.expect(";")?;
            }
        }
    }

    pub fn resolve(&self, at: Cursor<'_>, names: &str) -> Result<Props> {
        let mut result = BTreeMap::new();
        for (i, name) in names.split_whitespace().enumerate() {
            if i >= 32 {
                return Err(at.error("limit of 32 classes on an element"));
            }
            let class = self
                .classes
                .get(name)
                .ok_or_else(|| at.error(format!("undefined CSS class .{name}")))?;
            for (key, value) in class {
                let prior = result.entry(key).or_insert(value);
                if prior.0 < value.0 {
                    *prior = value;
                }
            }
        }
        Ok(result
            .into_iter()
            .map(|(k, (_, v))| (k.clone(), v.clone()))
            .collect())
    }
}
