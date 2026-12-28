// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Maifee Ul Asad
//
// Author: Maifee Ul Asad

//! The scene file: parse, transform, instantiate, and back out again.

use mua_math::{Quat, Vec3};
use mua_scene::format::{self, Document, ModelRef, Reference, SceneError, CURRENT_VERSION};
use mua_scene::{Scene, Transform};

const FILE: &str = r#"{
  "version": 1,
  "models": [
    { "name": "crate", "path": "models/crate.glb" },
    { "name": "lamp", "path": "models/lamp.gltf" }
  ],
  "nodes": [
    { "name": "room" },
    { "name": "table", "parent": 0, "translation": [1.0, 0.0, -2.0], "model": "crate" },
    { "name": "lamp", "parent": 1, "translation": [0.0, 0.8, 0.0], "model": "lamp" },
    { "name": "hidden", "parent": 0, "visible": false, "scale": [2.0, 2.0, 2.0] }
  ]
}
"#;

#[test]
fn a_file_loads_into_a_live_scene() {
    let (scene, document) = format::load(FILE).expect("loads");
    assert_eq!(document.version, CURRENT_VERSION);
    assert_eq!(document.models.len(), 2);
    assert_eq!(scene.len(), 4);

    let room = scene.find("room").expect("room");
    let table = scene.find("table").expect("table");
    let lamp = scene.find("lamp").expect("lamp");
    assert_eq!(scene.node(table).expect("alive").parent(), Some(room));
    assert_eq!(scene.node(lamp).expect("alive").parent(), Some(table));

    // The lamp sits on the table, which sits in the room: the hierarchy
    // composed, which is the whole reason a scene file has parents.
    let world = scene.world_matrix(lamp).expect("alive");
    assert_eq!(world.transform_point3(Vec3::ZERO), Vec3::new(1.0, 0.8, -2.0));
}

#[test]
fn references_are_resolved_to_indices() {
    let (scene, document) = format::load(FILE).expect("loads");
    assert_eq!(document.nodes[1].model, Some(Reference::Resolved(0)), "crate is model 0");
    assert_eq!(document.nodes[2].model, Some(Reference::Resolved(1)));
    let table = scene.find("table").expect("table");
    assert_eq!(scene.node(table).expect("alive").meshes, vec![0]);
}

#[test]
fn parsing_leaves_references_unresolved() {
    // The two stages are separate so a tool can read a file whose references
    // are broken in order to fix them.
    let document = format::parse(FILE).expect("parses");
    assert_eq!(document.nodes[1].model, Some(Reference::Unresolved("crate".to_owned())));
    assert_eq!(document.nodes[1].model.as_ref().and_then(Reference::index), None);
}

#[test]
fn a_reference_to_nothing_names_the_line_and_the_name() {
    let text = FILE.replace(r#""model": "crate""#, r#""model": "absent""#);
    let mut document = format::parse(&text).expect("parses");
    let error = format::transform_all(&mut document).unwrap_err();
    match &error {
        SceneError::Unresolved { line, name, kind } => {
            assert_eq!(name, "absent");
            assert_eq!(*kind, "model");
            assert!(*line >= 8, "it is on the table's line, not line 0: {line}");
        }
        other => panic!("{other:?}"),
    }
    assert!(error.to_string().contains("absent"), "{error}");
}

#[test]
fn visibility_and_scale_survive_the_round_trip() {
    let (scene, document) = format::load(FILE).expect("loads");
    let hidden = scene.find("hidden").expect("hidden");
    assert!(!scene.node(hidden).expect("alive").visible);
    assert_eq!(scene.node(hidden).expect("alive").local.scale, Vec3::new(2.0, 2.0, 2.0));

    let text = format::write(&document);
    assert!(text.contains("\"visible\": false"), "{text}");
    let (again, _) = format::load(&text).expect("reloads");
    let hidden = again.find("hidden").expect("hidden");
    assert!(!again.node(hidden).expect("alive").visible);
}

#[test]
fn writing_a_document_round_trips_it_exactly() {
    // The editor's save path. If this drifts, every save changes the file.
    let document = {
        let mut d = format::parse(FILE).expect("parses");
        format::transform_all(&mut d).expect("transforms");
        d
    };
    let text = format::write(&document);
    let mut again = format::parse(&text).expect("re-parses");
    format::transform_all(&mut again).expect("transforms");

    // Line numbers legitimately differ — they describe the text, not the
    // scene — so they are cleared before comparing.
    let strip = |d: &Document| {
        let mut d = d.clone();
        for node in &mut d.nodes {
            node.line = 0;
        }
        d
    };
    assert_eq!(strip(&again), strip(&document));
}

#[test]
fn writing_is_deterministic() {
    // A saved file that changes when the scene did not is a version-control
    // diff that means nothing.
    let (_, document) = format::load(FILE).expect("loads");
    assert_eq!(format::write(&document), format::write(&document));
}

#[test]
fn defaults_are_omitted() {
    // So a hand-written file stays small and a diff shows what was set.
    let (_, document) = format::load(FILE).expect("loads");
    let text = format::write(&document);
    assert!(!text.contains("\"scale\": [1.0, 1.0, 1.0]"), "{text}");
    assert!(!text.contains("\"visible\": true"), "{text}");
    assert!(!text.contains("\"rotation\": [0.0, 0.0, 0.0, 1.0]"), "{text}");
}

#[test]
fn a_rotation_survives_a_save_and_load_without_drifting() {
    // A save/load cycle that loses a thousandth per save is a scene that
    // rotates on its own over a week of editing.
    let mut scene = Scene::new();
    let spun = Quat::from_axis_angle(Vec3::new(1.0, 2.0, 3.0).normalize(), 0.987_65);
    scene.add_root("spun", Transform::from_rotation(spun));

    let mut document = format::to_document(&scene, &[]);
    for _ in 0..20 {
        let text = format::write(&document);
        document = format::parse(&text).expect("re-parses");
        format::transform_all(&mut document).expect("transforms");
    }
    let back = document.nodes[0].transform.rotation;
    assert!(
        (back.x - spun.x).abs() < 1.0e-6 && (back.w - spun.w).abs() < 1.0e-6,
        "twenty saves drifted: {back:?} against {spun:?}"
    );
}

#[test]
fn a_scene_edited_live_saves_back_out() {
    // The whole arrangement: load, change, save, and the change is in the file.
    let (mut scene, document) = format::load(FILE).expect("loads");
    let table = scene.find("table").expect("table");
    scene.node_mut(table).expect("alive").local =
        Transform::from_translation(Vec3::new(9.0, 0.0, 0.0));
    scene.add_root("new", Transform::IDENTITY);

    let saved = format::to_document(&scene, &document.models);
    let text = format::write(&saved);
    assert!(text.contains("\"new\""), "{text}");
    assert!(text.contains("[9.0, 0.0, 0.0]"), "{text}");

    let (reloaded, _) = format::load(&text).expect("reloads");
    assert_eq!(reloaded.len(), 5);
    let table = reloaded.find("table").expect("table");
    assert_eq!(reloaded.node(table).expect("alive").local.translation, Vec3::new(9.0, 0.0, 0.0));
}

#[test]
fn a_file_from_the_future_is_refused_with_advice() {
    let text = FILE.replace("\"version\": 1", "\"version\": 99");
    let error = format::load(&text).unwrap_err();
    match error {
        SceneError::Version { found, supported } => {
            assert_eq!(found, 99);
            assert_eq!(supported, CURRENT_VERSION);
        }
        other => panic!("{other:?}"),
    }
    // Silently dropping whatever the newer version added would be worse.
    assert!(format::load(&text).unwrap_err().to_string().contains("newer engine"));
}

#[test]
fn malformed_structure_is_reported_rather_than_guessed_at() {
    for (text, expected) in [
        (r#"{"nodes": []}"#, "version"),
        (r#"{"version": 1}"#, "nodes"),
        (r#"{"version": 1, "nodes": [{"name": "a", "parent": 7}]}"#, "parent 7"),
        (r#"{"version": 1, "nodes": [{"name": "a", "parent": 0}]}"#, "its own parent"),
        (r#"{"version": 1, "models": [{"path": "x"}], "nodes": []}"#, "no \"name\""),
        (r#"{"version": 1, "models": [{"name": "x"}], "nodes": []}"#, "no \"path\""),
    ] {
        let error = format::load(text).unwrap_err();
        assert!(error.to_string().contains(expected), "wanted {expected:?}, got: {error}");
    }
}

#[test]
fn malformed_json_reports_its_line() {
    let error = format::load("{\n  \"version\": 1,\n  \"nodes\": oops\n}").unwrap_err();
    assert!(matches!(error, SceneError::Syntax { .. }), "{error:?}");
    assert!(error.to_string().contains("line 3"), "{error}");
}

#[test]
fn an_empty_scene_round_trips() {
    let document = Document { version: CURRENT_VERSION, ..Document::default() };
    let text = format::write(&document);
    let (scene, back) = format::load(&text).expect("loads");
    assert!(scene.is_empty());
    assert_eq!(back.nodes.len(), 0);
}

#[test]
fn a_node_listed_before_its_parent_still_loads() {
    // Nothing requires a file to be ordered, and a hand-edited one will not be.
    let text = r#"{
      "version": 1,
      "nodes": [
        { "name": "child", "parent": 1, "translation": [1.0, 0.0, 0.0] },
        { "name": "parent", "translation": [0.0, 5.0, 0.0] }
      ]
    }"#;
    let (scene, _) = format::load(text).expect("loads");
    let child = scene.find("child").expect("child");
    assert_eq!(
        scene.world_matrix(child).expect("alive").transform_point3(Vec3::ZERO),
        Vec3::new(1.0, 5.0, 0.0)
    );
}

#[test]
fn a_cycle_in_a_file_does_not_hang_instantiation() {
    // Two nodes each claiming the other as a parent. Nothing in the format
    // prevents writing it, and instantiating must still terminate.
    let text = r#"{
      "version": 1,
      "nodes": [
        { "name": "a", "parent": 1 },
        { "name": "b", "parent": 0 }
      ]
    }"#;
    let (scene, document) = format::load(text).expect("parses — the cycle is not a syntax error");
    // Neither is a root, so the breadth-first walk starts nowhere and the
    // scene comes out empty rather than looping.
    assert!(document.roots.is_empty());
    assert!(scene.is_empty());
}

#[test]
fn names_with_quotes_and_newlines_survive() {
    let mut scene = Scene::new();
    scene.add_root("a \"quoted\"\nname\twith\\escapes", Transform::IDENTITY);
    let document = format::to_document(&scene, &[]);
    let text = format::write(&document);
    let (back, _) = format::load(&text).expect("reloads");
    assert_eq!(
        back.node(back.roots()[0]).expect("alive").name,
        "a \"quoted\"\nname\twith\\escapes"
    );
}

#[test]
fn the_models_table_survives_a_round_trip_by_name() {
    // Indices are an implementation detail; the file refers to models by name,
    // so reordering the table does not silently repoint every node.
    let models = vec![
        ModelRef { name: "crate".into(), path: "a.glb".into() },
        ModelRef { name: "lamp".into(), path: "b.glb".into() },
    ];
    let mut scene = Scene::new();
    let id = scene.add_root("thing", Transform::IDENTITY);
    scene.node_mut(id).expect("alive").meshes = vec![1];

    let document = format::to_document(&scene, &models);
    let text = format::write(&document);
    assert!(text.contains("\"model\": \"lamp\""), "written by name: {text}");
}

#[test]
fn a_mesh_index_with_no_model_behind_it_is_not_written() {
    // Writing an index the table cannot name produces a file that will not
    // load — the worst thing a save path can do, and what the editor's first
    // round trip did.
    let mut scene = Scene::new();
    let id = scene.add_root("thing", Transform::IDENTITY);
    scene.node_mut(id).expect("alive").meshes = vec![7];

    let document = format::to_document(&scene, &[]);
    assert_eq!(document.nodes[0].model, None);

    let text = format::write(&document);
    assert!(!text.contains("\"model\""), "{text}");
    format::load(&text).expect("the file it wrote must be a file it can read");
}

#[test]
fn a_model_entry_missing_a_path_names_its_line() {
    // Models used to report line 0 while nodes reported a real line. A file
    // with forty models and one typo should say which one.
    let text =
        FILE.replace(r#"{ "name": "lamp", "path": "models/lamp.gltf" }"#, r#"{ "name": "lamp" }"#);
    match format::parse(&text).unwrap_err() {
        SceneError::Malformed { line, detail } => {
            assert!(detail.contains("lamp"), "{detail}");
            assert_eq!(line, 5, "the lamp is the second model, on line 5");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_nested_children_array_is_an_error_that_says_what_to_do() {
    // This is the file a person writes the first time, and it used to parse
    // into a one-node scene with no complaint — the subtree vanished.
    let text = r#"{
  "version": 1,
  "nodes": [
    { "name": "room", "children": [ { "name": "crate" } ] }
  ]
}"#;
    match format::parse(text).unwrap_err() {
        SceneError::Malformed { line, detail } => {
            assert!(detail.contains("parent"), "it names the fix: {detail}");
            assert_eq!(line, 4);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_misspelled_key_is_an_error_rather_than_a_default() {
    // "scal" silently meant "scale 1, 1, 1", which looks exactly like a model
    // exported at the wrong size.
    let text = FILE.replace(r#""scale""#, r#""scal""#);
    match format::parse(&text).unwrap_err() {
        SceneError::Malformed { detail, .. } => {
            assert!(detail.contains("scal"), "{detail}");
            assert!(detail.contains("scale"), "it lists what was expected: {detail}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_unknown_key_on_the_model_table_or_the_root_is_an_error_too() {
    let text = FILE.replace(r#""path": "models/crate.glb""#, r#""file": "models/crate.glb""#);
    assert!(matches!(format::parse(&text), Err(SceneError::Malformed { .. })));

    let text = FILE.replace(r#""version": 1,"#, r#""version": 1, "author": "me","#);
    match format::parse(&text).unwrap_err() {
        SceneError::Malformed { detail, .. } => assert!(detail.contains("author"), "{detail}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn everything_the_writer_emits_still_reads_back() {
    // The check that makes strictness safe: if `write` ever emitted a key the
    // parser does not accept, the editor would save files it cannot open.
    let (scene, document) = format::load(FILE).expect("loads");
    let written = format::write(&format::to_document(&scene, &document.models));
    format::load(&written).expect("a file this build wrote is a file it can read");
}
