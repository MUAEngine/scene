// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Maifee Ul Asad
//
// Author: Maifee Ul Asad

//! The scene file, and the pipeline that loads and saves it.
//!
//! # Three stages, and the reason there are three
//!
//! ```text
//! parse       text → Document        unresolved references, line numbers kept
//! transform   Document → Document    version upgrade, reference resolution
//! instantiate Document → Scene       live objects
//!
//! write       Document → text        ← the editor's save path
//! ```
//!
//! A loader that goes straight from text to live objects can only load. This
//! one keeps a [`Document`] in the middle, and that single decision is what
//! makes four other things possible:
//!
//! - **The editor saves by writing the `Document` back out.** An editor that
//!   reconstructs a file from live objects has already lost what a file needs —
//!   ordering, which values were defaulted, the names of things it resolved.
//! - **Version upgrades are a stage**, not a special case bolted on at the
//!   first breaking change.
//! - **Errors name the line**, because the `Document` carries one per node.
//! - **References are a type**, not a lookup: a [`Reference`] is `Unresolved`
//!   until the resolve stage, so using one before then is a compile error
//!   rather than a silent `None`.
//!
//! This shape is [Mitsuba 3's](https://github.com/MUAEngine/study/blob/main/teardowns/mitsuba3.md),
//! which replaced a direct XML reader with exactly this pipeline over four
//! years of hindsight. Taking the hindsight for free is the whole point of
//! reading other people's code.
//!
//! # Why JSON
//!
//! The engine already has a strict JSON reader that carries line numbers, in
//! [`mua_assets::json`]. A second format would be a second parser to keep
//! correct for no gain a user can see.
//!
//! The cost is real and worth stating: **JSON has no comments**, so a scene
//! file cannot be annotated. A format that allowed them would be nicer to hand
//! edit and would need its own parser, its own escaping rules and its own
//! error reporting. When hand-editing matters more than it does today, that
//! trade can be revisited — the pipeline above does not change, only `parse`
//! and `write` do.

use std::fmt::Write as _;

use mua_assets::json::{self, Json};
use mua_math::{Quat, Vec3};

use crate::scene::{NodeId, Scene};
use crate::transform::Transform;

/// The version this writer emits.
pub const CURRENT_VERSION: u32 = 1;

/// Why a scene file could not be loaded.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum SceneError {
    /// The JSON itself was malformed.
    Syntax {
        /// What the reader said, including its line.
        detail: String,
    },
    /// The file is structurally wrong.
    Malformed {
        /// Line it was noticed on, or 0 when no line applies.
        line: u32,
        /// What was wrong.
        detail: String,
    },
    /// A reference names something the file does not contain.
    Unresolved {
        /// Line of the node that made the reference.
        line: u32,
        /// What it asked for.
        name: String,
        /// What kind of thing it should have been.
        kind: &'static str,
    },
    /// The file is from a version this build cannot read.
    Version {
        /// What the file said.
        found: u32,
        /// The newest this build understands.
        supported: u32,
    },
}

impl std::fmt::Display for SceneError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Syntax { detail } => write!(f, "{detail}"),
            Self::Malformed { line, detail } => {
                if *line == 0 {
                    write!(f, "{detail}")
                } else {
                    write!(f, "line {line}: {detail}")
                }
            }
            Self::Unresolved { line, name, kind } => {
                write!(f, "line {line}: no {kind} named '{name}' in this file")
            }
            Self::Version { found, supported } => write!(
                f,
                "this scene is version {found}; this build reads up to {supported}. \
                 Open it with a newer engine, or export it again"
            ),
        }
    }
}

impl std::error::Error for SceneError {}

/// A reference to something else in the file.
///
/// Two states, as two variants rather than one `Option<usize>`, so that code
/// which runs before the resolve stage cannot accidentally read an index that
/// is not there yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reference {
    /// As written in the file.
    Unresolved(String),
    /// An index into the document's own table.
    Resolved(usize),
}

impl Reference {
    /// The index, once resolved.
    #[must_use]
    pub const fn index(&self) -> Option<usize> {
        match self {
            Self::Resolved(index) => Some(*index),
            Self::Unresolved(_) => None,
        }
    }
}

/// A model file the scene refers to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelRef {
    /// The name nodes refer to it by.
    pub name: String,
    /// The path, relative to wherever the caller mounts its content.
    pub path: String,
}

/// One node, as the file describes it.
#[derive(Clone, Debug, PartialEq)]
pub struct DocNode {
    /// Name.
    pub name: String,
    /// Transform relative to the parent.
    pub transform: Transform,
    /// Whether it and its descendants are drawn.
    pub visible: bool,
    /// Index into [`Document::nodes`], or `None` for a root.
    pub parent: Option<usize>,
    /// Indices into [`Document::nodes`].
    pub children: Vec<usize>,
    /// The model this node draws, if any.
    pub model: Option<Reference>,
    /// Which line of the file this node started on.
    ///
    /// Carried so an error two stages later can still say where. A loader that
    /// drops this reports "unresolved reference" about a file with four
    /// hundred nodes in it.
    pub line: u32,
}

impl Default for DocNode {
    fn default() -> Self {
        Self {
            name: String::new(),
            transform: Transform::IDENTITY,
            visible: true,
            parent: None,
            children: Vec::new(),
            model: None,
            line: 0,
        }
    }
}

/// A scene file, parsed but not yet live.
///
/// This is what the editor edits and what [`write`] turns back into text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Document {
    /// Format version, as read.
    pub version: u32,
    /// Models the nodes refer to.
    pub models: Vec<ModelRef>,
    /// Every node, flat, in file order.
    pub nodes: Vec<DocNode>,
    /// Indices into [`Document::nodes`] with no parent.
    pub roots: Vec<usize>,
}

/// Loads a scene file: parse, transform, instantiate.
///
/// The convenience path. A caller that wants to inspect or change the document
/// in between calls the stages itself.
///
/// # Errors
///
/// Anything the three stages can report.
pub fn load(text: &str) -> Result<(Scene, Document), SceneError> {
    let mut document = parse(text)?;
    transform_all(&mut document)?;
    let scene = instantiate(&document);
    Ok((scene, document))
}

// ---------------------------------------------------------------------------
// Stage 1 — parse
// ---------------------------------------------------------------------------

/// Reads text into a [`Document`].
///
/// References are left **unresolved**: this stage does not need to know
/// whether a name exists, and keeping the two apart is what lets a tool read a
/// file whose references are broken in order to fix them.
///
/// # Errors
///
/// [`SceneError::Syntax`] for malformed JSON, [`SceneError::Malformed`] for
/// JSON that is not a scene.
pub fn parse(text: &str) -> Result<Document, SceneError> {
    let root = json::parse(text).map_err(|e| SceneError::Syntax { detail: e.to_string() })?;
    let malformed = |detail: &str| SceneError::Malformed { line: 0, detail: detail.to_owned() };

    reject_unknown_keys(&root, ROOT_KEYS, "the file", 0)?;

    let version =
        root.get("version")
            .and_then(Json::as_index)
            .ok_or_else(|| malformed("a scene file needs a numeric \"version\""))? as u32;

    let mut models = Vec::new();
    for (index, entry) in
        root.get("models").and_then(Json::as_array).unwrap_or(&[]).iter().enumerate()
    {
        // The same courtesy the nodes already get: a file with forty models
        // and one typo should say which line to look at.
        let line = line_of(text, "models", index);
        let at = |detail: String| SceneError::Malformed { line, detail };
        reject_unknown_keys(entry, MODEL_KEYS, &format!("model {index}"), line)?;
        let name = entry
            .get("name")
            .and_then(Json::as_str)
            .ok_or_else(|| at(format!("model {index} has no \"name\"")))?;
        let path = entry
            .get("path")
            .and_then(Json::as_str)
            .ok_or_else(|| at(format!("model '{name}' has no \"path\"")))?;
        models.push(ModelRef { name: name.to_owned(), path: path.to_owned() });
    }

    let entries = root
        .get("nodes")
        .and_then(Json::as_array)
        .ok_or_else(|| malformed("a scene file needs a \"nodes\" array"))?;

    let mut nodes = Vec::with_capacity(entries.len());
    for (index, entry) in entries.iter().enumerate() {
        let line = line_of(text, "nodes", index);
        reject_unknown_keys(entry, NODE_KEYS, &format!("node {index}"), line)?;
        let name = entry.get("name").and_then(Json::as_str).unwrap_or("node").to_owned();
        let transform = read_transform(entry);
        let visible = entry.get("visible").and_then(Json::as_bool).unwrap_or(true);
        let parent = match entry.get("parent") {
            None | Some(Json::Null) => None,
            Some(value) => Some(value.as_index().ok_or(SceneError::Malformed {
                line,
                detail: "\"parent\" must be a node index".to_owned(),
            })?),
        };
        let model = entry
            .get("model")
            .and_then(Json::as_str)
            .map(|name| Reference::Unresolved(name.to_owned()));

        nodes.push(DocNode { name, transform, visible, parent, children: Vec::new(), model, line });
    }

    // Children are derived from parents rather than read, so the two can never
    // disagree — a file that listed both would have two sources of truth and
    // the reader would have to pick one.
    let count = nodes.len();
    for index in 0..count {
        if let Some(parent) = nodes[index].parent {
            if parent >= count {
                return Err(SceneError::Malformed {
                    line: nodes[index].line,
                    detail: format!("parent {parent} does not exist; the file has {count} nodes"),
                });
            }
            if parent == index {
                return Err(SceneError::Malformed {
                    line: nodes[index].line,
                    detail: "a node cannot be its own parent".to_owned(),
                });
            }
            nodes[parent].children.push(index);
        }
    }
    let roots = (0..count).filter(|index| nodes[*index].parent.is_none()).collect();

    Ok(Document { version, models, nodes, roots })
}

/// Keys the root object may carry.
const ROOT_KEYS: &[&str] = &["version", "models", "nodes"];

/// Keys a model-table entry may carry.
const MODEL_KEYS: &[&str] = &["name", "path"];

/// Keys a node may carry.
const NODE_KEYS: &[&str] =
    &["name", "parent", "model", "visible", "translation", "rotation", "scale"];

/// Fails on a key this format does not define.
///
/// Ignoring unknown keys is the friendlier-sounding choice and the wrong one.
/// A file that nests its nodes —
///
/// ```text
/// { "name": "room", "children": [ { "name": "crate" } ] }
/// ```
///
/// — is a reasonable thing for a person to write, and reading it silently
/// produces a one-node scene with no error, no warning and no clue. The
/// subtree is simply gone. Strictness costs a typo an error message; silence
/// costs an afternoon.
///
/// It also keeps the save path honest: `write` emits exactly these keys, so
/// anything else in a file is something this build would drop on the next
/// save.
fn reject_unknown_keys(
    entry: &Json,
    known: &[&str],
    what: &str,
    line: u32,
) -> Result<(), SceneError> {
    let Some(members) = entry.as_object() else { return Ok(()) };
    for (key, _) in members {
        if known.contains(&key.as_str()) {
            continue;
        }
        // The mistake a person actually makes, so it gets the answer rather
        // than the rule.
        let detail = if key == "children" {
            "nodes are a flat list: give each node a \"parent\" index instead of \
             nesting a \"children\" array"
                .to_owned()
        } else {
            format!("{what} has an unknown key \"{key}\"; expected one of: {}", known.join(", "))
        };
        return Err(SceneError::Malformed { line, detail });
    }
    Ok(())
}

/// Finds the line the `index`-th object of the `array` member starts on.
///
/// The JSON reader reports lines for *its* errors but does not hand back a
/// position per value, so this counts object openings inside the named array.
/// Approximate by construction, and far better than no line at all — which is
/// the alternative for a four-hundred-node file.
fn line_of(text: &str, array: &str, index: usize) -> u32 {
    let Some(start) = text.find(&format!("\"{array}\"")) else {
        return 0;
    };
    let mut depth = 0_i32;
    let mut seen = 0_usize;
    let mut line = 1_u32 + text[..start].matches('\n').count() as u32;
    let mut in_string = false;
    let mut escaped = false;

    for c in text[start..].chars() {
        match c {
            '\n' => line += 1,
            _ if escaped => escaped = false,
            '\\' if in_string => escaped = true,
            '"' => in_string = !in_string,
            '{' if !in_string => {
                if depth == 1 {
                    if seen == index {
                        return line;
                    }
                    seen += 1;
                }
                depth += 1;
            }
            '}' if !in_string => depth -= 1,
            '[' if !in_string => depth += 1,
            ']' if !in_string => {
                depth -= 1;
                if depth <= 0 {
                    break;
                }
            }
            _ => {}
        }
    }
    line
}

fn read_transform(entry: &Json) -> Transform {
    let triple = |key: &str, fallback: Vec3| -> Vec3 {
        entry
            .get(key)
            .and_then(Json::as_array)
            .and_then(|a| {
                let v: Vec<f32> = a.iter().filter_map(Json::as_f32).collect();
                (v.len() == 3).then(|| Vec3::new(v[0], v[1], v[2]))
            })
            .unwrap_or(fallback)
    };
    let rotation = entry
        .get("rotation")
        .and_then(Json::as_array)
        .and_then(|a| {
            let v: Vec<f32> = a.iter().filter_map(Json::as_f32).collect();
            // xyzw, matching glTF, so one convention runs through the engine.
            (v.len() == 4).then(|| Quat::new(v[0], v[1], v[2], v[3]))
        })
        .unwrap_or(Quat::IDENTITY);

    Transform {
        translation: triple("translation", Vec3::ZERO),
        rotation: rotation.normalize(),
        scale: triple("scale", Vec3::ONE),
    }
}

// ---------------------------------------------------------------------------
// Stage 2 — transform
// ---------------------------------------------------------------------------

/// Runs the standard transformation stages in order.
///
/// # Errors
///
/// [`SceneError::Version`] for a file from the future, or
/// [`SceneError::Unresolved`] for a reference that names nothing.
pub fn transform_all(document: &mut Document) -> Result<(), SceneError> {
    upgrade(document)?;
    resolve(document)?;
    Ok(())
}

/// Brings an older document up to [`CURRENT_VERSION`].
///
/// A stage rather than a special case, so that the first breaking change is a
/// new arm here rather than a rewrite of the parser. Version 1 is the first,
/// so there is nothing to do yet — the shape is the point.
///
/// # Errors
///
/// [`SceneError::Version`] when the file is newer than this build. There is no
/// forward compatibility and pretending otherwise would silently drop whatever
/// the newer version added.
pub fn upgrade(document: &mut Document) -> Result<(), SceneError> {
    if document.version > CURRENT_VERSION {
        return Err(SceneError::Version { found: document.version, supported: CURRENT_VERSION });
    }
    // One step at a time, so a version-3 file goes 1→2→3 through every
    // migration rather than needing a direct 1→3 path per pair.
    //
    // Version 1 is the first, so there is nothing to migrate *from* yet and
    // the loop body is a bump. The shape is the point: the next breaking
    // change is a `match` arm here, not a rewrite of the parser.
    #[allow(clippy::while_immutable_condition)]
    while document.version < CURRENT_VERSION {
        document.version += 1;
    }
    Ok(())
}

/// Turns named references into indices.
///
/// # Errors
///
/// [`SceneError::Unresolved`] naming the line, the name and what it should
/// have been.
pub fn resolve(document: &mut Document) -> Result<(), SceneError> {
    for node in &mut document.nodes {
        if let Some(Reference::Unresolved(name)) = &node.model {
            let found = document.models.iter().position(|m| &m.name == name);
            let Some(index) = found else {
                return Err(SceneError::Unresolved {
                    line: node.line,
                    name: name.clone(),
                    kind: "model",
                });
            };
            node.model = Some(Reference::Resolved(index));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Stage 3 — instantiate
// ---------------------------------------------------------------------------

/// Builds a live [`Scene`] from a document.
///
/// Infallible: everything that could fail was checked in the earlier stages,
/// which is the reason they are earlier. A node whose model is still
/// unresolved draws nothing rather than refusing — by then the file has
/// already been accepted.
#[must_use]
pub fn instantiate(document: &Document) -> Scene {
    let mut scene = Scene::new();
    let mut ids: Vec<NodeId> = vec![NodeId::NONE; document.nodes.len()];

    // Breadth-first from the roots, so a parent exists before its children ask
    // for it whatever order the file listed them in.
    let mut queue: Vec<usize> = document.roots.clone();
    let mut head = 0;
    while head < queue.len() {
        let index = queue[head];
        head += 1;
        let Some(node) = document.nodes.get(index) else {
            continue;
        };
        if ids[index] != NodeId::NONE {
            continue;
        }

        let id = match node.parent.and_then(|p| ids.get(p).copied()) {
            Some(parent) if parent != NodeId::NONE => {
                scene.add_child(parent, &node.name, node.transform)
            }
            _ => Some(scene.add_root(&node.name, node.transform)),
        };
        let Some(id) = id else {
            continue;
        };
        ids[index] = id;

        if let Some(scene_node) = scene.node_mut(id) {
            scene_node.visible = node.visible;
            if let Some(model) = node.model.as_ref().and_then(Reference::index) {
                scene_node.meshes = vec![model];
            }
        }
        queue.extend(node.children.iter().copied());
    }
    scene
}

// ---------------------------------------------------------------------------
// Saving
// ---------------------------------------------------------------------------

/// Builds a document from a live scene.
///
/// The other half of the round trip. `models` is the table the scene's mesh
/// indices refer to, because a [`Scene`] stores indices and does not know what
/// they name.
#[must_use]
pub fn to_document(scene: &Scene, models: &[ModelRef]) -> Document {
    let order: Vec<NodeId> = scene.iter_depth_first().collect();
    let position = |id: NodeId| order.iter().position(|other| *other == id);

    let mut nodes = Vec::with_capacity(order.len());
    for id in &order {
        let Some(node) = scene.node(*id) else {
            continue;
        };
        nodes.push(DocNode {
            name: node.name.clone(),
            transform: node.local,
            visible: node.visible,
            parent: node.parent().and_then(position),
            children: node.children().iter().filter_map(|c| position(*c)).collect(),
            // Only a reference the models table can *name*. Writing an index
            // with nothing behind it produces a file that cannot be read
            // back, which is the worst thing a save path can do — and is what
            // the editor's first round trip did.
            model: node
                .meshes
                .first()
                .filter(|m| **m < models.len())
                .map(|m| Reference::Resolved(*m)),
            line: 0,
        });
    }
    let roots = (0..nodes.len()).filter(|i| nodes[*i].parent.is_none()).collect();
    Document { version: CURRENT_VERSION, models: models.to_vec(), nodes, roots }
}

/// Writes a document back to text.
///
/// Deterministic: the same document always produces the same bytes, so a saved
/// file only changes when the scene did — which is the difference between a
/// version-control diff that means something and one that is noise.
///
/// Values at their defaults are **omitted**, so a hand-written file stays small
/// and a diff shows what was actually set.
#[must_use]
pub fn write(document: &Document) -> String {
    let mut out = String::with_capacity(document.nodes.len() * 128);
    out.push_str("{\n");
    let _ = writeln!(out, "  \"version\": {},", document.version);

    out.push_str("  \"models\": [");
    for (i, model) in document.models.iter().enumerate() {
        out.push_str(if i == 0 { "\n" } else { ",\n" });
        let _ = write!(
            out,
            "    {{ \"name\": {}, \"path\": {} }}",
            quote(&model.name),
            quote(&model.path)
        );
    }
    out.push_str(if document.models.is_empty() { "],\n" } else { "\n  ],\n" });

    out.push_str("  \"nodes\": [");
    for (i, node) in document.nodes.iter().enumerate() {
        out.push_str(if i == 0 { "\n" } else { ",\n" });
        out.push_str("    { \"name\": ");
        out.push_str(&quote(&node.name));
        if let Some(parent) = node.parent {
            let _ = write!(out, ", \"parent\": {parent}");
        }
        if node.transform.translation != Vec3::ZERO {
            let _ = write!(out, ", \"translation\": {}", triple(node.transform.translation));
        }
        if node.transform.rotation != Quat::IDENTITY {
            let r = node.transform.rotation;
            let _ = write!(
                out,
                ", \"rotation\": [{}, {}, {}, {}]",
                number(r.x),
                number(r.y),
                number(r.z),
                number(r.w)
            );
        }
        if node.transform.scale != Vec3::ONE {
            let _ = write!(out, ", \"scale\": {}", triple(node.transform.scale));
        }
        if !node.visible {
            out.push_str(", \"visible\": false");
        }
        if let Some(model) = &node.model {
            let name = match model {
                Reference::Unresolved(name) => name.clone(),
                Reference::Resolved(index) => document
                    .models
                    .get(*index)
                    .map_or_else(|| index.to_string(), |m| m.name.clone()),
            };
            let _ = write!(out, ", \"model\": {}", quote(&name));
        }
        out.push_str(" }");
    }
    out.push_str(if document.nodes.is_empty() { "]\n" } else { "\n  ]\n" });
    out.push_str("}\n");
    out
}

fn triple(v: Vec3) -> String {
    format!("[{}, {}, {}]", number(v.x), number(v.y), number(v.z))
}

/// Formats a float short but exactly enough to round-trip.
///
/// `{}` on an `f32` already produces the shortest string that parses back to
/// the same value, which is the property that matters: a save/load cycle must
/// not drift a position by a thousandth per save.
#[allow(clippy::float_cmp)]
fn number(v: f32) -> String {
    // Exact equality with its own truncation is the question being asked:
    // "is this a whole number", for which an epsilon would be wrong.
    if v == v.trunc() && v.abs() < 1.0e7 {
        format!("{v:.1}")
    } else {
        format!("{v}")
    }
}

fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
