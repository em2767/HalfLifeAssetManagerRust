use serde_json::{Map, Value, json};

fn prop(entries: Vec<(&str, Value)>) -> Value {
    let mut map = Map::new();
    for (key, value) in entries {
        map.insert(key.to_string(), value);
    }
    Value::Object(map)
}

fn object(properties: Value, required: &[&str]) -> Value {
    let mut map = Map::new();
    map.insert("type".to_string(), json!("object"));
    map.insert("properties".to_string(), properties);
    if !required.is_empty() {
        map.insert("required".to_string(), json!(required));
    }
    map.insert("additionalProperties".to_string(), json!(false));
    Value::Object(map)
}

fn tool(name: &str, description: &str, schema: Value, read_only: bool, destructive: bool) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": schema,
        "annotations": {
            "title": name,
            "readOnlyHint": read_only,
            "destructiveHint": destructive,
            "idempotentHint": read_only,
            "openWorldHint": false,
        }
    })
}

fn asset_id() -> (&'static str, Value) {
    (
        "asset_id",
        json!({
            "type": "integer",
            "minimum": 0,
            "description": "Asset id from model_open/model_list; defaults to the active asset."
        }),
    )
}

fn vec3(description: &str) -> Value {
    json!({
        "type": "array",
        "items": { "type": "number" },
        "minItems": 3,
        "maxItems": 3,
        "description": description
    })
}

fn view_override_props() -> Vec<(&'static str, Value)> {
    vec![
        (
            "camera",
            json!({
                "type": "object",
                "description": "Camera override. Angles are degrees; origin/target are world-space points.",
                "properties": {
                    "kind": { "type": "string", "enum": ["arc_ball", "free_look", "first_person"] },
                    "origin": vec3("Explicit eye position."),
                    "pitch": { "type": "number", "description": "Pitch in degrees (-89..89)." },
                    "yaw": { "type": "number", "description": "Yaw in degrees." },
                    "distance": { "type": "number", "description": "Arc-ball distance in model units." },
                    "fov": { "type": "number", "description": "Vertical field of view in degrees (1..179)." },
                    "target": vec3("Arc-ball target point.")
                },
                "additionalProperties": false
            }),
        ),
        (
            "sequence",
            json!({ "type": "integer", "description": "Sequence index (0-based), or -1 for the bind pose." }),
        ),
        (
            "frame",
            json!({ "type": "number", "description": "Animation frame within the sequence." }),
        ),
        (
            "pose_skeleton",
            json!({ "type": "boolean", "description": "Render the unanimated skeleton pose (no sequence)." }),
        ),
        (
            "bodygroup",
            json!({
                "description": "Bodygroup choice: {index, value} or an array of those objects.",
                "oneOf": [
                    {
                        "type": "object",
                        "properties": {
                            "index": { "type": "integer", "minimum": 0 },
                            "value": { "type": "integer", "minimum": 0 }
                        },
                        "required": ["index", "value"],
                        "additionalProperties": false
                    },
                    {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "index": { "type": "integer", "minimum": 0 },
                                "value": { "type": "integer", "minimum": 0 }
                            },
                            "required": ["index", "value"],
                            "additionalProperties": false
                        }
                    }
                ]
            }),
        ),
        (
            "skin",
            json!({ "type": "integer", "minimum": 0, "description": "Skin family index." }),
        ),
        (
            "render_mode",
            json!({ "type": "string", "enum": ["wireframe", "flat_shaded", "smooth_shaded", "texture_shaded"] }),
        ),
        (
            "display_flags",
            json!({
                "type": "array",
                "items": {
                    "type": "string",
                    "enum": ["ground", "bones", "hitboxes", "attachments", "bbox", "cbox", "normals", "axes", "origin", "crosshair", "wireframe_overlay", "eye_position", "shadow"]
                },
                "description": "When provided, enables exactly these display overlays (all others off)."
            }),
        ),
        (
            "ground",
            json!({ "type": "boolean", "description": "Show the ground plane." }),
        ),
        (
            "shadow",
            json!({ "type": "boolean", "description": "Show the ground shadow." }),
        ),
        (
            "background",
            json!({
                "description": "Background color: [r,g,b] or [r,g,b,a] in 0..1, or a #rrggbb hex string.",
                "oneOf": [
                    { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 4 },
                    { "type": "string" }
                ]
            }),
        ),
        (
            "transparent",
            json!({ "type": "boolean", "description": "Render with a transparent background (alpha channel)." }),
        ),
        (
            "width",
            json!({ "type": "integer", "description": "Image width in pixels (clamped to 16..4096, default 1280)." }),
        ),
        (
            "height",
            json!({ "type": "integer", "description": "Image height in pixels (clamped to 16..4096, default 720)." }),
        ),
    ]
}

fn view_schema(required: &[&str], include_extra: Vec<(&'static str, Value)>) -> Value {
    let mut entries = vec![asset_id()];
    entries.extend(view_override_props());
    entries.extend(include_extra);
    object(prop(entries), required)
}

fn render_props() -> Vec<(&'static str, Value)> {
    vec![
        (
            "format",
            json!({
                "type": "string",
                "enum": ["png", "bmp", "jpg", "jpeg", "webp"],
                "description": "Output image format (default png). WebP is lossless; JPEG has no alpha."
            }),
        ),
        (
            "path",
            json!({ "type": "string", "description": "Optional output path inside the write root; when omitted the image is returned as an inline image content block." }),
        ),
    ]
}

fn generic_action_schema(extra: Vec<(&'static str, Value)>) -> Value {
    let mut entries = vec![asset_id()];
    entries.extend(extra);
    object(prop(entries), &[])
}

pub fn tool_definitions(bridge: bool) -> Vec<Value> {
    let mut tools = vec![
        tool(
            "model_open",
            "Open a .mdl or .dol StudioModel file from the read/write roots into the session and make it active. Returns asset_id, type, counts and a compact summary.",
            object(
                prop(vec![(
                    "path",
                    json!({ "type": "string", "description": "Model path: relative to the read roots (searched in declaration order, then the write root) or absolute inside any read/write root." }),
                )]),
                &["path"],
            ),
            false,
            false,
        ),
        tool(
            "model_list",
            "List the models open in the session (asset_id, path, name, modified, active).",
            object(prop(vec![]), &[]),
            true,
            false,
        ),
        tool(
            "model_close",
            "Close an open model. Models with unsaved edits require discard:true.",
            generic_action_schema(vec![(
                "discard",
                json!({ "type": "boolean", "description": "Discard unsaved changes (default false)." }),
            )]),
            false,
            true,
        ),
        tool(
            "model_overview",
            "Compact overview of a model: type, flags, bounds, counts, sequence/bodypart/texture/attachment/hitbox summaries and undo state. Start here before inspecting sections.",
            generic_action_schema(vec![]),
            true,
            false,
        ),
        tool(
            "model_section",
            "Return a paginated slice of one model section. Use events with `sequence` to page through a sequence's events. Prefer this over dumping full data.",
            object(
                prop(vec![
                    asset_id(),
                    (
                        "section",
                        json!({
                            "type": "string",
                            "enum": ["metadata", "bones", "sequences", "events", "bodyparts", "textures", "attachments", "hitboxes", "controllers", "pose_parameters"]
                        }),
                    ),
                    (
                        "sequence",
                        json!({ "type": "integer", "minimum": 0, "description": "Sequence index for the `events` section (defaults to the active sequence)." }),
                    ),
                    (
                        "offset",
                        json!({ "type": "integer", "minimum": 0, "description": "Zero-based item offset (default 0)." }),
                    ),
                    (
                        "limit",
                        json!({ "type": "integer", "minimum": 1, "maximum": 200, "description": "Page size (default 25, max 200)." }),
                    ),
                ]),
                &["section"],
            ),
            true,
            false,
        ),
        tool(
            "model_validate",
            "Validate a model in memory: field validators, structural checks and a serialization roundtrip (never writes files). Returns valid, errors, warnings and roundtrip info.",
            generic_action_schema(vec![]),
            true,
            false,
        ),
        tool(
            "model_set_properties",
            "Edit model metadata as undoable commands: eye position, bounding/clipping boxes, flags and origin offset. Vectors are [x,y,z] in model units; all inputs are validated before applying.",
            generic_action_schema(vec![
                ("eye", vec3("Eye position.")),
                ("bbox_min", vec3("Bounding box minimum.")),
                ("bbox_max", vec3("Bounding box maximum.")),
                ("cbox_min", vec3("Clipping box minimum.")),
                ("cbox_max", vec3("Clipping box maximum.")),
                (
                    "flags",
                    json!({ "type": "integer", "description": "Model header flags." }),
                ),
                ("origin_offset", vec3("Offset added to root bone axes.")),
            ]),
            false,
            false,
        ),
        tool(
            "model_edit_bone",
            "Edit one bone as an undoable command. Only provided fields change. `axes` updates axis values/scales/controller links (index 0..5); `controllers` sets controller ids by axis (null or -1 detaches).",
            object(
                prop(vec![
                    asset_id(),
                    ("index", json!({ "type": "integer", "minimum": 0 })),
                    ("name", json!({ "type": "string" })),
                    ("flags", json!({ "type": "integer" })),
                    (
                        "parent",
                        json!({ "type": ["integer", "null"], "description": "Parent bone index, or -1/null for a root bone." }),
                    ),
                    (
                        "axes",
                        json!({
                            "type": "array",
                            "maxItems": 6,
                            "items": {
                                "type": "object",
                                "properties": {
                                    "value": { "type": "number" },
                                    "scale": { "type": "number" },
                                    "controller": { "type": ["integer", "null"] }
                                },
                                "additionalProperties": false
                            }
                        }),
                    ),
                    (
                        "controllers",
                        json!({
                            "type": "array",
                            "maxItems": 6,
                            "items": { "type": ["integer", "null"] }
                        }),
                    ),
                ]),
                &["index"],
            ),
            false,
            false,
        ),
        tool(
            "model_rename_submodel",
            "Rename a submodel (bodypart model) with uniqueness/length validation.",
            object(
                prop(vec![
                    asset_id(),
                    ("bodypart", json!({ "type": "integer", "minimum": 0 })),
                    ("model", json!({ "type": "integer", "minimum": 0 })),
                    ("name", json!({ "type": "string" })),
                ]),
                &["bodypart", "model", "name"],
            ),
            false,
            false,
        ),
        tool(
            "model_edit_sequence",
            "Edit sequence properties (label, fps, flags, looping, activity, activity_weight) undoably. Only provided fields change; label max 32 bytes, fps 0.01..1000.",
            object(
                prop(vec![
                    asset_id(),
                    ("index", json!({ "type": "integer", "minimum": 0 })),
                    ("label", json!({ "type": "string" })),
                    ("fps", json!({ "type": "number" })),
                    (
                        "flags",
                        json!({ "type": "integer", "description": "Raw sequence flags; looping overrides bit STUDIO_LOOPING." }),
                    ),
                    ("looping", json!({ "type": "boolean" })),
                    (
                        "activity",
                        json!({ "type": "integer", "minimum": 0, "maximum": 1000000 }),
                    ),
                    (
                        "activity_weight",
                        json!({ "type": "integer", "minimum": 0, "maximum": 1000000 }),
                    ),
                ]),
                &["index"],
            ),
            false,
            false,
        ),
        tool(
            "model_edit_event",
            "Add, update or remove a sequence event (frame 0..num_frames, event_id -1e6..1e6, options max 64 bytes). `index` is required for update/remove and the insert position for add.",
            object(
                prop(vec![
                    asset_id(),
                    ("sequence", json!({ "type": "integer", "minimum": 0 })),
                    (
                        "action",
                        json!({ "type": "string", "enum": ["add", "update", "remove"] }),
                    ),
                    ("index", json!({ "type": "integer", "minimum": 0 })),
                    ("frame", json!({ "type": "integer" })),
                    ("event_id", json!({ "type": "integer" })),
                    (
                        "type",
                        json!({ "type": "integer", "description": "Event type (BS_EVENT_TYPE)." }),
                    ),
                    ("options", json!({ "type": "string" })),
                ]),
                &["sequence", "action"],
            ),
            false,
            false,
        ),
        tool(
            "model_edit_attachment",
            "Add, update or remove an attachment. For add, omitted fields default to name `attachmentN`, bone 0, zero origin and unit vectors; for update/remove `index` is required.",
            object(
                prop(vec![
                    asset_id(),
                    (
                        "action",
                        json!({ "type": "string", "enum": ["add", "update", "remove"] }),
                    ),
                    ("index", json!({ "type": "integer", "minimum": 0 })),
                    ("name", json!({ "type": "string" })),
                    ("bone", json!({ "type": "integer", "minimum": 0 })),
                    (
                        "origin",
                        vec3("Attachment origin in model units (-16384..16384)."),
                    ),
                    (
                        "vectors",
                        json!({ "type": "array", "items": vec3("Attachment axis vector."), "minItems": 3, "maxItems": 3 }),
                    ),
                ]),
                &["action"],
            ),
            false,
            false,
        ),
        tool(
            "model_edit_hitbox",
            "Add, update or remove a hitbox. `index` is required for update/remove; min must not exceed max (range -16384..16384).",
            object(
                prop(vec![
                    asset_id(),
                    (
                        "action",
                        json!({ "type": "string", "enum": ["add", "update", "remove"] }),
                    ),
                    ("index", json!({ "type": "integer", "minimum": 0 })),
                    ("bone", json!({ "type": "integer", "minimum": 0 })),
                    (
                        "group",
                        json!({ "type": "integer", "minimum": 0, "maximum": 1024 }),
                    ),
                    ("min", vec3("Hitbox minimum.")),
                    ("max", vec3("Hitbox maximum.")),
                ]),
                &["action"],
            ),
            false,
            false,
        ),
        tool(
            "model_edit_controller",
            "Edit a bone controller and its bone/axis attachment undoably. Only provided fields change; bone -1/null detaches it.",
            object(
                prop(vec![
                    asset_id(),
                    ("index", json!({ "type": "integer", "minimum": 0 })),
                    (
                        "type",
                        json!({ "type": "integer", "description": "Controller type flags (STUDIO_X..STUDIO_AZR)." }),
                    ),
                    ("start", json!({ "type": "number" })),
                    ("end", json!({ "type": "number" })),
                    ("rest", json!({ "type": "integer" })),
                    ("index_value", json!({ "type": "integer" })),
                    (
                        "bone",
                        json!({ "type": ["integer", "null"], "description": "Bone index, or -1/null to detach." }),
                    ),
                    (
                        "axis",
                        json!({ "type": "integer", "minimum": 0, "maximum": 5 }),
                    ),
                ]),
                &["index"],
            ),
            false,
            false,
        ),
        tool(
            "model_edit_pose",
            "Set a pose parameter value undoably (within the parameter's start..end range).",
            object(
                prop(vec![
                    asset_id(),
                    ("index", json!({ "type": "integer", "minimum": 0 })),
                    ("value", json!({ "type": "number" })),
                ]),
                &["index", "value"],
            ),
            false,
            false,
        ),
        tool(
            "model_edit_texture",
            "Edit a texture (name, flags) and/or flip all model normals undoably. Only provided fields/actions run.",
            object(
                prop(vec![
                    asset_id(),
                    ("index", json!({ "type": "integer", "minimum": 0 })),
                    ("name", json!({ "type": "string" })),
                    ("flags", json!({ "type": "integer" })),
                    (
                        "flip_normals",
                        json!({ "type": "boolean", "description": "When true, flip model normals (uses this command's model-wide flip)." }),
                    ),
                ]),
                &["index"],
            ),
            false,
            false,
        ),
        tool(
            "model_import_texture",
            "Replace a texture's pixels from an image file (PNG/BMP/JPEG/WebP) inside the read/write roots, quantized to the StudioModel palette.",
            object(
                prop(vec![
                    asset_id(),
                    ("index", json!({ "type": "integer", "minimum": 0 })),
                    (
                        "path",
                        json!({ "type": "string", "description": "Image path relative to the read roots (searched in declaration order, then the write root) or absolute inside any root." }),
                    ),
                ]),
                &["index", "path"],
            ),
            false,
            false,
        ),
        tool(
            "model_undo",
            "Undo the last edit on a model.",
            generic_action_schema(vec![]),
            false,
            false,
        ),
        tool(
            "model_redo",
            "Redo the last undone edit on a model.",
            generic_action_schema(vec![]),
            false,
            false,
        ),
        tool(
            "model_save",
            "Save a model. Without `path` saves in place and requires the model to be inside the write root; with `path` saves as a new file inside the write root.",
            generic_action_schema(vec![(
                "path",
                json!({ "type": "string", "description": "Optional save-as path inside the write root." }),
            )]),
            false,
            false,
        ),
        tool(
            "render_view",
            "Render a model view headlessly and return an inline image content block (plus metadata) or write it to `path` inside the write root. Supports camera, sequence/frame/pose, bodygroups, skin, render mode, display overlays, ground/shadow/background/transparency and PNG/BMP/JPEG/WebP.",
            view_schema(&[], render_props()),
            false,
            false,
        ),
        tool(
            "render_views",
            "Render several model views in one MCP call, reusing one GPU renderer. For LLM context efficiency the default (`inline:false`) saves every job to its `path` inside the write root and returns only compact metadata; set `inline:true` to also return image content blocks for each job. Max 32 jobs; a failing job returns an error naming its index (earlier jobs already written stay on disk).",
            object(
                prop(vec![
                    (
                        "jobs",
                        json!({
                            "type": "array",
                            "minItems": 1,
                            "maxItems": 32,
                            "items": view_schema(&[], render_props()),
                            "description": "Render jobs; each accepts the same fields as render_view."
                        }),
                    ),
                    (
                        "inline",
                        json!({
                            "type": "boolean",
                            "description": "When false (default) every job must provide `path` and only metadata is returned. When true, image content blocks are returned for each job (paths are still written when provided)."
                        }),
                    ),
                ]),
                &["jobs"],
            ),
            false,
            false,
        ),
        tool(
            "view_get",
            "Read the saved preview overrides for an asset (set with view_set).",
            generic_action_schema(vec![]),
            true,
            false,
        ),
        tool(
            "view_set",
            "Store reusable render overrides for an asset (same fields as render_view overrides). Passing an empty object clears them; provided fields are merged into the stored set (null removes a field).",
            view_schema(&[], vec![]),
            false,
            false,
        ),
        tool(
            "export_texture",
            "Export a texture as PNG/BMP/JPEG/WebP to a path inside the write root (optional integer/nearest scale 0.05..8).",
            object(
                prop(vec![
                    asset_id(),
                    ("index", json!({ "type": "integer", "minimum": 0 })),
                    ("path", json!({ "type": "string" })),
                    (
                        "format",
                        json!({ "type": "string", "enum": ["png", "bmp", "jpg", "jpeg", "webp"] }),
                    ),
                    (
                        "scale",
                        json!({ "type": "number", "description": "Output scale factor (default 1, range 0.05..8)." }),
                    ),
                ]),
                &["index", "path"],
            ),
            false,
            false,
        ),
        tool(
            "export_uv_map",
            "Export the UV/wireframe map image for a texture to a path inside the write root.",
            object(
                prop(vec![
                    asset_id(),
                    ("index", json!({ "type": "integer", "minimum": 0 })),
                    ("path", json!({ "type": "string" })),
                    (
                        "image_scale",
                        json!({ "type": "number", "description": "Image scale factor (default 1, range 0.5..8)." }),
                    ),
                    (
                        "line_width",
                        json!({ "type": "number", "description": "Line width (default 1, range 0.5..20)." }),
                    ),
                ]),
                &["index", "path"],
            ),
            false,
            false,
        ),
        tool(
            "export_qc",
            "Export QC data text for a model: returned as JSON text when `path` is omitted, or written to a file inside the write root.",
            generic_action_schema(vec![(
                "path",
                json!({ "type": "string", "description": "Optional output path (typically .qc) inside the write root." }),
            )]),
            false,
            false,
        ),
    ];
    if bridge {
        tools.push(tool(
            "ui_inspect",
            "Inspect the live GUI window state (active asset, camera, selection, dock panels, last message) when connected with --bridge.",
            object(prop(vec![]), &[]),
            true,
            false,
        ));
        tools.push(tool(
            "ui_screenshot",
            "Capture the current GUI viewport (active scene or texture view) as an inline image or save it inside the GUI's write root. Only available with --bridge.",
            object(
                prop(vec![
                    ("path", json!({ "type": "string", "description": "Optional output path inside the GUI write root." })),
                    ("width", json!({ "type": "integer", "description": "Optional capture width (defaults to viewport width or 1280)." })),
                    ("height", json!({ "type": "integer", "description": "Optional capture height (defaults to viewport height or 720)." })),
                ]),
                &[],
            ),
            false,
            false,
        ));
    }
    tools
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_is_bridge_aware_and_has_unique_names() {
        let headless = tool_definitions(false);
        let bridge = tool_definitions(true);
        assert_eq!(bridge.len(), headless.len() + 2);
        let mut names: Vec<&str> = Vec::new();
        for tool in &bridge {
            let name = tool["name"].as_str().unwrap_or("");
            assert!(!name.is_empty());
            assert!(!names.contains(&name), "duplicate tool {name}");
            names.push(name);
            assert_eq!(tool["inputSchema"]["type"], "object");
        }
        assert!(names.contains(&"ui_inspect"));
        assert!(names.contains(&"render_view"));
        assert!(!headless.iter().any(|t| t["name"] == "ui_inspect"));
    }
}
