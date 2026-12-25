// Горожане: вершина лежит в осях своей кости, матрицы костей считает процессор (`pose.rs`).
// uv.x — номер кости, номер человека — метка меша. Один шейдер для картинки и для теней.
import bevy_pbr::render::{
    mesh_functions,
    view_transformations::position_world_to_clip,
};

@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{Vertex, VertexOutput, decompress_vertex};
@else
import bevy_pbr::render::forward_io::{Vertex, VertexOutput, decompress_vertex};

@group(3) @binding(100) var<storage, read> bones: array<vec4<f32>>;

// Строк на человека: 20 костей по 3; то же число в pose.rs.
const ROWS = 60u;

struct Moved {
    p: vec3<f32>,
    n: vec3<f32>,
}

fn bend(p: vec3<f32>, n: vec3<f32>, uv: vec2<f32>, instance: u32) -> Moved {
    let row = mesh_functions::get_tag(instance) * ROWS + u32(uv.x + 0.5) * 3u;
    let x = bones[row];
    let y = bones[row + 1u];
    let z = bones[row + 2u];
    let at = vec4(p, 1.0);
    return Moved(
        vec3(dot(x, at), dot(y, at), dot(z, at)),
        normalize(vec3(dot(x.xyz, n), dot(y.xyz, n), dot(z.xyz, n))),
    );
}

@if(!PREPASS_PIPELINE)
@vertex
fn vertex(compressed: Vertex) -> VertexOutput {
    let instance = compressed.instance_index;
    let in = decompress_vertex(compressed, instance);
    let moved = bend(in.position, in.normal, in.uv, instance);
    var out: VertexOutput;
    let world_from_local = mesh_functions::get_world_from_local(instance);
    out.world_position = mesh_functions::mesh_position_local_to_world(world_from_local, vec4(moved.p, 1.0));
    out.world_normal = mesh_functions::mesh_normal_local_to_world(moved.n, instance);
    out.position = position_world_to_clip(out.world_position.xyz);
    out.uv = vec2(0.0);
    // цвет вершины — sRGB: так тёмные тона не теряются в одном байте
    out.color = vec4(pow(in.color.rgb, vec3(2.2)), 1.0);
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = instance;
    return out;
}

@if(PREPASS_PIPELINE)
@vertex
fn vertex(compressed: Vertex) -> VertexOutput {
    let instance = compressed.instance_index;
    let in = decompress_vertex(compressed, instance);
    var out: VertexOutput;
    var local = in.position;
@if(VERTEX_UVS_A) {
    local = bend(in.position, vec3(0.0, 1.0, 0.0), in.uv, instance).p;
    out.uv = vec2(0.0);
}
@if(VERTEX_COLORS)
    out.color = in.color;
    let world_from_local = mesh_functions::get_world_from_local(instance);
    out.world_position = mesh_functions::mesh_position_local_to_world(world_from_local, vec4(local, 1.0));
@if(NORMAL_PREPASS_OR_DEFERRED_PREPASS && VERTEX_NORMALS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(in.normal, instance);
@if(MOTION_VECTOR_PREPASS)
    out.previous_world_position = out.world_position;
    out.position = position_world_to_clip(out.world_position.xyz);
@if(UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
}
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = instance;
    return out;
}
