//! XML as small trees. Nothing is ever fetched for a document, it can define no entities of its own, and it is refused if it
//! is not whole.

use dragonfly_core::Failure;
use quick_xml::XmlVersion;
use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;

/// No real document comes near it.
const DEEP: usize = 100;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Element {
    /// Without the prefix of a namespace.
    pub name: String,
    pub attributes: Vec<(String, String)>,
    pub inside: Vec<Inside>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Inside {
    Text(String),
    Element(Element),
}

impl Element {
    /// The value of an attribute, empty if there is none.
    pub fn attribute(&self, name: &str) -> &str {
        self.attributes.iter().find(|(n, _)| n == name).map_or("", |(_, v)| v)
    }

    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.inside.iter().filter_map(|i| match i {
            Inside::Element(e) => Some(e),
            Inside::Text(_) => None,
        })
    }

    /// The elements at the end of a path of names, in their order.
    pub fn all(&self, path: &[&str]) -> Vec<&Element> {
        let mut here = vec![self];
        for name in path {
            here = here.into_iter().flat_map(Element::elements).filter(|e| e.name == *name).collect();
        }
        here
    }

    /// The text of the first element at the end of a path, empty if there is none.
    pub fn value(&self, path: &[&str]) -> String {
        self.all(path).first().map(|e| e.words()).unwrap_or_default()
    }

    /// The texts at the end of a path that are not empty.
    pub fn values(&self, path: &[&str]) -> Vec<String> {
        self.all(path).iter().map(|e| e.words()).filter(|t| !t.is_empty()).collect()
    }

    /// All text inside, as it stands there.
    pub fn text(&self) -> String {
        let mut out = String::new();
        self.collect(&mut out);
        out
    }

    fn collect(&self, out: &mut String) {
        for i in &self.inside {
            match i {
                Inside::Text(t) => out.push_str(t),
                Inside::Element(e) => e.collect(out),
            }
        }
    }

    /// All text inside with one space where there was white space, and none at the ends.
    pub fn words(&self) -> String {
        words(&self.text())
    }
}

/// One space where there was white space, and none at the ends.
pub fn words(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for w in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(w);
    }
    out
}

/// A whole document as a tree.
pub fn tree(text: &str) -> Result<Element, Failure> {
    each(text, "", &mut |_| Ok(()))
}

/// Hands over every element with this name, one after the other, so that a large document is never in memory as a tree. What
/// is left of the document comes back.
pub fn each(text: &str, name: &str, take: &mut dyn FnMut(Element) -> Result<(), Failure>) -> Result<Element, Failure> {
    let mut reader = Reader::from_str(text);
    let mut open: Vec<Element> = Vec::new();
    let mut root = None;
    // How many of the open elements have the name.
    let mut within = 0;
    loop {
        let event = reader
            .read_event()
            .map_err(|e| Failure(format!("the XML is broken near byte {}: {e}", reader.error_position())))?;
        let (new, closed) = match event {
            Event::Start(e) => (Some(element(&e)?), false),
            Event::Empty(e) => (Some(element(&e)?), true),
            Event::End(_) => (None, true),
            Event::Text(t) => {
                push(&mut open, &t.xml10_content());
                continue;
            }
            Event::CData(t) => {
                push(&mut open, &t.xml10_content());
                continue;
            }
            Event::GeneralRef(r) => {
                let text = match r.resolve_char_ref().map_err(|e| Failure(format!("the XML is broken: {e}")))? {
                    Some(c) => c.to_string(),
                    None => match quick_xml::escape::resolve_xml_entity(&r) {
                        Some(t) => t.to_string(),
                        None if &*r == "nbsp" => "\u{a0}".to_string(),
                        // Not known here, so it stays as it is.
                        None => format!("&{};", &*r),
                    },
                };
                push(&mut open, &text);
                continue;
            }
            Event::Eof => break,
            Event::Comment(_) | Event::Decl(_) | Event::PI(_) | Event::DocType(_) => continue,
        };
        if let Some(e) = new {
            if root.is_some() {
                return Err("the XML has more than one root".into());
            }
            if open.len() >= DEEP {
                return Err(Failure(format!("the XML is more than {DEEP} elements deep")));
            }
            within += usize::from(e.name == name);
            open.push(e);
        }
        if closed {
            let e = open.pop().ok_or("the XML closes what it has not opened")?;
            let taken = e.name == name && within == 1;
            within -= usize::from(e.name == name);
            match open.last_mut() {
                _ if taken => take(e)?,
                Some(parent) => parent.inside.push(Inside::Element(e)),
                None => root = Some(e),
            }
        }
    }
    if !open.is_empty() {
        return Err("the XML ends in the middle: the document is not whole".into());
    }
    root.ok_or_else(|| "this is no XML".into())
}

fn push(open: &mut [Element], text: &str) {
    if let Some(e) = open.last_mut() {
        match e.inside.last_mut() {
            Some(Inside::Text(t)) => t.push_str(text),
            _ => e.inside.push(Inside::Text(text.to_string())),
        }
    }
}

fn element(e: &BytesStart) -> Result<Element, Failure> {
    let mut attributes = Vec::new();
    for a in e.attributes() {
        let bad = |e: &dyn std::fmt::Display| Failure(format!("the XML has a broken attribute: {e}"));
        let a = a.map_err(|e| bad(&e))?;
        let value = a.normalized_value(XmlVersion::Implicit1_0).map_err(|e| bad(&e))?;
        attributes.push((a.key.local_name().as_ref().to_string(), value.into_owned()));
    }
    Ok(Element { name: e.local_name().as_ref().to_string(), attributes, inside: Vec::new() })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = r#"<?xml version="1.0"?><!-- c -->
        <x:list xmlns:x="u" date="2026&#45;12-18"><head>Q &amp; <b>A</b>&#xa0;1</head>
        <item n="1"><name>One</name><name/><name>Two  <i>and</i> a half</name></item>
        <item n="2"><![CDATA[<raw>]]>&unknown;<item n="3"/></item></x:list>"#;

    #[test]
    fn items_are_handed_over_and_the_rest_comes_back() {
        let mut items = Vec::new();
        let root = each(DOC, "item", &mut |e| {
            items.push(e);
            Ok(())
        })
        .unwrap();
        assert_eq!((root.name.as_str(), root.attribute("date"), root.attribute("none")), ("list", "2026-12-18", ""));
        assert_eq!(root.value(&["head"]), "Q & A 1");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].values(&["name"]), ["One", "Two and a half"]);
        assert_eq!((items[0].value(&["name"]), items[0].value(&["no", "name"])), ("One".into(), String::new()));
        assert_eq!(items[1].text(), "<raw>&unknown;");
        // One inside another belongs to it.
        assert_eq!(items[1].all(&["item"])[0].attribute("n"), "3");
        assert_eq!(tree(DOC).unwrap().all(&["item"]).len(), 2);
    }

    #[test]
    fn half_a_document_is_an_error() {
        for broken in
            ["", "text", "<a>", "<a><b></a>", "<a></b>", "<a/><b/>", "<a>&#xffffffff;</a>", "<a x='1' x='2'/>"]
        {
            assert!(tree(broken).is_err(), "{broken}");
        }
        for n in 1..DOC.len() {
            if let Some(part) = DOC.get(..n) {
                assert!(tree(part).is_err(), "{part}");
            }
        }
        assert!(tree(&"<a>".repeat(200_000)).unwrap_err().0.contains("deep"));
        let deep = "<a>".repeat(DEEP) + &"</a>".repeat(DEEP);
        assert!(tree(&deep).is_ok());
    }

    #[test]
    fn entities_of_its_own_are_not_followed() {
        let bomb = r#"<!DOCTYPE a [<!ENTITY b "lol"><!ENTITY c "&b;&b;&b;"><!ENTITY f SYSTEM "file:///etc/passwd">]><a>&c;&f;</a>"#;
        assert_eq!(tree(bomb).unwrap().text(), "&c;&f;");
    }

    #[test]
    fn a_failure_of_the_taker_ends_it() {
        let mut n = 0;
        let e = each(DOC, "item", &mut |_| {
            n += 1;
            Err("enough".into())
        });
        assert_eq!((e, n), (Err(Failure("enough".into())), 1));
    }
}
