//! Compile the text and variable subset of Fluent used by the desktop.
//! Static labels stay borrowed and formatting is checked by the Rust compiler.
use fluent_syntax::{
    ast::{Entry, Expression, InlineExpression, PatternElement},
    parser,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    fmt::Write,
    fs,
    path::PathBuf,
};

struct Message {
    text: String,
    vars: BTreeSet<String>,
}
fn load(lang: &str) -> BTreeMap<String, Message> {
    let path = format!("locales/{lang}.ftl");
    println!("cargo:rerun-if-changed={path}");
    let source = fs::read_to_string(&path).unwrap();
    let resource =
        parser::parse(source.as_str()).unwrap_or_else(|(_, errors)| panic!("{path}: {errors:?}"));
    let mut messages = BTreeMap::new();
    for entry in resource.body {
        let msg = match entry {
            Entry::Message(m) => m,
            Entry::Comment(_) | Entry::GroupComment(_) | Entry::ResourceComment(_) => continue,
            _ => panic!("Unsupported entry in {path}"),
        };
        let key = msg.id.name.replace('-', "_");
        assert!(msg.attributes.is_empty(), "Unexpected attributes on {key}");
        let mut text = String::new();
        let mut vars = BTreeSet::new();
        for element in msg.value.expect("missing translation").elements {
            match element {
                PatternElement::TextElement { value } => text.push_str(value),
                PatternElement::Placeable {
                    expression: Expression::Inline(InlineExpression::VariableReference { id }),
                } => {
                    let name = id.name;
                    vars.insert(name.to_owned());
                    let field = name
                        .strip_prefix("arg")
                        .filter(|p| p.parse::<usize>().is_ok())
                        .unwrap_or(name);
                    write!(text, "{{{field}}}").unwrap();
                }
                PatternElement::Placeable {
                    expression: Expression::Inline(InlineExpression::StringLiteral { value }),
                } if value.trim().is_empty() => text.push_str(value),
                _ => panic!("Unsupported expression in {key}"),
            }
        }
        assert!(
            messages
                .insert(key.clone(), Message { text, vars })
                .is_none(),
            "Duplicate {key}"
        );
    }
    messages
}
fn main() {
    let ru = load("ru");
    let en = load("en");
    assert_eq!(
        ru.keys().collect::<Vec<_>>(),
        en.keys().collect::<Vec<_>>(),
        "Translation keys differ"
    );
    let mut output = String::new();
    let mut rules = String::from("#[macro_export]\nmacro_rules! tr {\n");
    for (key, original) in ru {
        let translated = &en[&key];
        assert_eq!(
            original.vars, translated.vars,
            "Translation variables differ for {key}"
        );
        let (a, b) = (original.text, &translated.text);
        if original.vars.is_empty() {
            writeln!(
                output,
                "pub fn {key}()->&'static str {{if english() {{{b:?}}} else {{{a:?}}}}}"
            )
            .unwrap();
            continue;
        }
        let has_named = original.vars.iter().any(|key| {
            !key.strip_prefix("arg")
                .is_some_and(|n| n.parse::<usize>().is_ok())
        });
        let (named, args) = if has_named {
            (",[$($name:ident),+]", "$(,$name=$name)+")
        } else {
            ("", "")
        };
        writeln!(rules,"({key}{named} $(, $value:expr)* $(,)?)=>{{ if $crate::i18n::english(){{format!({b:?} $(,$value)*{args})}}else{{format!({a:?} $(,$value)*{args})}} }};").unwrap();
    }
    rules.push_str("($key:ident) => { $crate::i18n::$key() };\n}\n");
    output.push_str(&rules);
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("strings.rs"),
        output,
    )
    .unwrap();
}
