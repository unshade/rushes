//! Talks to the server as an agent would, with an editor in place of the window.
#![allow(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    reason = "test helpers: clippy only exempts #[test] functions by itself"
)]

use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};

use rmcp::{
    RoleClient, ServiceExt,
    model::{CallToolRequestParams, ContentBlock},
    service::RunningService,
};
use rushes_domain::{Grade, Media, TimelineId};
use rushes_engine::{Editor, LutLibrary, Request, Snapshot};
use rushes_mcp::{Tools, Window};
use serde_json::{Value, json};

/// Applies edits like the real window. A "picture" is the text `<file> <frame> <size>`.
struct FakeWindow(Mutex<Editor>);

impl Window for FakeWindow {
    fn ask(&self, request: Request) -> Result<(PathBuf, Snapshot), String> {
        let mut editor = self.0.lock().unwrap();
        let mut playhead = 0;
        match request {
            Request::Read => {}
            Request::Edit {
                revision, edits, ..
            } => {
                if revision != editor.revision() {
                    return Err("changed".to_owned());
                }
                editor.apply_all(edits).map_err(|error| error.to_string())?;
            }
            Request::Undo { .. } => {
                editor.undo();
            }
            Request::Show { frame, .. } => playhead = frame,
        }
        let snapshot = Snapshot {
            project: editor.project().clone(),
            revision: editor.revision(),
            is_saved: true,
            timeline: TimelineId("classic".into()),
            playhead,
            selected: None,
        };
        Ok(("/videos/project.json".into(), snapshot))
    }

    fn picture(
        &self,
        _: &Path,
        media: &Media,
        grade: &Grade,
        frame: u64,
        size: (u32, u32),
    ) -> Result<Vec<u8>, String> {
        Ok(format!("{} {frame} {size:?} {grade:?}", media.path.display()).into_bytes())
    }

    fn luts(&self) -> &dyn LutLibrary {
        &OneLut
    }
}

struct OneLut;

impl LutLibrary for OneLut {
    fn list(&self) -> Result<Vec<String>, String> {
        Ok(vec!["teal".to_owned()])
    }

    fn install(&self, file: &Path) -> Result<String, String> {
        Err(format!("{} is not a LUT", file.display()))
    }

    fn copy_to_project(&self, name: &str, folder: &Path) -> Result<PathBuf, String> {
        assert_eq!(folder, Path::new("/videos"));
        match name {
            "teal" => Ok("luts/teal.cube".into()),
            _ => Err(format!("unknown LUT `{name}`")),
        }
    }
}

type Client = RunningService<RoleClient, ()>;

/// Runs `check` with an agent connected to the real example project.
fn with_agent<F: Future<Output = ()>>(check: impl FnOnce(Client) -> F) {
    let project = include_str!("../../../examples/chablais.json");
    let editor = Editor::new(serde_json::from_str(project).unwrap());
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        tokio::spawn(async move {
            let server = Tools::new(FakeWindow(Mutex::new(editor)));
            server.serve(theirs).await.unwrap().waiting().await
        });
        check(().serve(ours).await.unwrap()).await;
    });
}

/// Calls a tool. Returns its content, or the text of its error.
async fn call(
    client: &Client,
    name: &'static str,
    arguments: Value,
) -> Result<Vec<ContentBlock>, String> {
    let arguments = arguments.as_object().unwrap().clone();
    let result = client
        .call_tool(CallToolRequestParams::new(name).with_arguments(arguments))
        .await
        .map_err(|error| error.to_string())?;
    if result.is_error == Some(true) {
        return Err(text(&result.content[0]));
    }
    Ok(result.content)
}

async fn state(client: &Client, name: &'static str, arguments: Value) -> Value {
    let content = call(client, name, arguments).await.unwrap();
    serde_json::from_str(&text(&content[0])).unwrap()
}

fn text(content: &ContentBlock) -> String {
    match content {
        ContentBlock::Text(text) => text.text.clone(),
        other => format!("{other:?}"),
    }
}

#[test]
fn an_agent_can_shift_a_shot_and_undo_it() {
    with_agent(async |agent| {
        let before = state(&agent, "read_project", json!({})).await;
        let shot = before["timelines"]["classic"]["clips"][3]["shot"]
            .as_str()
            .unwrap();
        let start = |state: &Value| state["shots"][shot]["start_ms"].as_i64().unwrap();
        let edit = |revision: &Value| {
            json!({
                "revision": revision,
                "note": "Later",
                "edits": [{ "action": "shift_shot", "shot": shot, "by_ms": 1000 }],
            })
        };

        let after = state(&agent, "edit_project", edit(&before["revision"])).await;
        assert!((start(&after) - start(&before) - 1000).abs() <= 9);

        let refused = call(&agent, "edit_project", edit(&before["revision"])).await;
        assert_eq!(refused.unwrap_err(), "changed");

        let undone = state(&agent, "undo", json!({ "revision": after["revision"] })).await;
        assert_eq!(undone["shots"], before["shots"]);
    });
}

#[test]
fn writing_back_what_was_read_changes_nothing() {
    with_agent(async |agent| {
        let before = state(&agent, "read_project", json!({})).await;
        let mut edits = Vec::new();
        for (name, shot) in before["shots"].as_object().unwrap() {
            edits.push(json!({
                "action": "set_shot", "shot": name, "media": shot["media"],
                "start_ms": shot["start_ms"], "end_ms": shot["end_ms"],
            }));
        }
        for clip in before["timelines"]["short"]["clips"].as_array().unwrap() {
            edits.push(json!({
                "action": "set_clip", "timeline": "short", "at": clip["at"], "shot": clip["shot"],
                "length_ms": clip["length_ms"], "dissolve_ms": clip["dissolve_ms"],
            }));
        }

        let edit = json!({ "revision": before["revision"], "note": "Same", "edits": edits });
        let after = state(&agent, "edit_project", edit).await;

        assert_eq!(after["shots"], before["shots"]);
        assert_eq!(after["timelines"], before["timelines"]);
    });
}

#[test]
fn pictures_are_labelled_and_spread_over_the_passage() {
    with_agent(async |agent| {
        let read = state(&agent, "read_project", json!({})).await;
        let name = read["media"]
            .as_object()
            .unwrap()
            .keys()
            .next()
            .unwrap()
            .clone();

        let passage = json!({ "media": name, "from_ms": 10_000, "to_ms": 20_000, "count": 2 });
        let content = call(&agent, "look_at_source", passage).await.unwrap();

        assert_eq!(content.len(), 4);
        for (label, expected) in [(&content[0], 12_500), (&content[2], 17_500)] {
            let ms: i64 = text(label).trim_end_matches(" ms").parse().unwrap();
            assert!((ms - expected).abs() <= 17, "{ms}");
        }
        assert!(
            matches!(&content[1], ContentBlock::Image(image) if image.mime_type == "image/jpeg")
        );

        let whole = json!({ "timeline": "short", "count": 200 });
        let content = call(&agent, "look_at_timeline", whole).await.unwrap();
        assert_eq!(content.len(), 24);
        assert!(text(&content[0]).starts_with("2500 ms, clip 1, shot "));
    });
}

#[test]
fn the_agent_is_told_what_is_wrong() {
    with_agent(async |agent| {
        for (tool, arguments, expected) in [
            (
                "look_at_timeline",
                json!({ "timeline": "nope" }),
                "unknown timeline `nope`",
            ),
            (
                "look_at_source",
                json!({ "media": "nope" }),
                "unknown media `nope`",
            ),
            (
                "look_at_timeline",
                json!({ "timeline": "short", "from_ms": 90_000 }),
                "empty or after the end",
            ),
            (
                "edit_project",
                json!({ "revision": 0, "note": "", "edits": [] }),
                "no edit",
            ),
            (
                "edit_project",
                json!({ "revision": 0, "note": "", "edits": [{ "action": "explode" }] }),
                "explode",
            ),
            (
                "edit_project",
                json!({ "revision": 0, "note": "", "edits": [
                    { "action": "set_look", "shot": "golden", "fantasy": 80 }
                ] }),
                "fantasy",
            ),
            (
                "edit_project",
                json!({ "revision": 0, "note": "", "edits": [
                    { "action": "set_look", "shot": "golden", "preset": "dreamy" }
                ] }),
                "unknown preset `dreamy`",
            ),
        ] {
            let error = call(&agent, tool, arguments).await.unwrap_err();
            assert!(error.contains(expected), "{error}");
        }
    });
}

#[test]
fn an_agent_can_give_a_shot_a_look() {
    with_agent(async |agent| {
        let before = state(&agent, "read_project", json!({})).await;
        let set = |state: &Value, mut settings: Value| {
            settings["action"] = "set_look".into();
            settings["shot"] = "golden".into();
            json!({ "revision": state["revision"], "note": "Look", "edits": [settings] })
        };
        assert_eq!(before["shots"]["golden"].get("look"), None);

        let settings = json!({ "lut": "teal", "lut_strength": 60 });
        let teal = state(&agent, "edit_project", set(&before, settings)).await;
        let both = state(
            &agent,
            "edit_project",
            set(&teal, json!({ "preset": "fantasy", "glow": 20 })),
        )
        .await;
        let look = &both["shots"]["golden"]["look"];
        assert_eq!((&look["lut"], &look["glow"]), (&json!("teal"), &json!(20)));

        assert_eq!(look["split_tone"], json!(50), "from the preset");

        let shift = json!({
            "action": "set_shot", "shot": "golden", "media": "0007", "start_ms": 0, "end_ms": 5000,
        });
        let edit = json!({ "revision": both["revision"], "note": "Other", "edits": [shift] });
        let moved = state(&agent, "edit_project", edit).await;
        assert_eq!(&moved["shots"]["golden"]["look"], look, "the look stays");

        let none = state(&agent, "edit_project", set(&moved, json!({ "lut": "" }))).await;
        assert_eq!(none["shots"]["golden"]["look"].get("lut"), None);
        let unknown = call(&agent, "edit_project", set(&none, json!({ "lut": "nope" }))).await;
        assert!(unknown.unwrap_err().contains("nope"));
        let installed = call(&agent, "install_lut", json!({ "file": "/a.txt" })).await;
        assert!(installed.unwrap_err().contains("not a LUT"));
    });
}

#[test]
fn an_agent_can_choose_the_lut_of_a_camera() {
    with_agent(async |agent| {
        let mut project = state(&agent, "read_project", json!({})).await;
        for (lut, expected) in [("teal", json!("teal")), ("", Value::Null)] {
            let edit = json!({ "action": "set_camera_lut", "media": "0007", "lut": lut });
            let input = json!({ "revision": project["revision"], "note": "", "edits": [edit] });
            project = state(&agent, "edit_project", input).await;
            assert_eq!(project["media"]["0007"]["camera_lut"], expected);
        }
        for (media, lut) in [("0007", "nope"), ("nope", "teal")] {
            let edit = json!({ "action": "set_camera_lut", "media": media, "lut": lut });
            let input = json!({ "revision": project["revision"], "note": "", "edits": [edit] });
            let error = call(&agent, "edit_project", input).await.unwrap_err();
            assert!(error.contains("nope"), "{error}");
        }
    });
}
