// Отрисовка модели в стиле MikuMikuDance: расчёты идут в гамма-пространстве,
// как в оригинале, поэтому текстуры и цель отрисовки не sRGB.

struct Globals {
    view_proj: mat4x4<f32>,
    view: mat4x4<f32>,
    // xyz — направление, в котором летит свет.
    light_dir: vec4<f32>,
    light_color: vec4<f32>,
    camera_pos: vec4<f32>,
    // x, y — размер кадра в пикселях; z — толщина контура в пикселях на единицу.
    viewport: vec4<f32>,
};

@group(0) @binding(0) var<uniform> g: Globals;

struct Material {
    diffuse: vec4<f32>,
    // rgb — цвет блика, a — степень.
    specular: vec4<f32>,
    ambient: vec4<f32>,
    edge_color: vec4<f32>,
    // x — толщина контура, y — режим сферы, z — есть текстура, w — есть toon.
    params: vec4<f32>,
};

@group(1) @binding(0) var<uniform> m: Material;
@group(1) @binding(1) var t_color: texture_2d<f32>;
@group(1) @binding(2) var t_sphere: texture_2d<f32>;
@group(1) @binding(3) var t_toon: texture_2d<f32>;
@group(1) @binding(4) var s_repeat: sampler;
@group(1) @binding(5) var s_clamp: sampler;

struct MeshIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) uv1: vec4<f32>,
    @location(4) edge_scale: f32,
};

struct MeshOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) sphere_uv: vec2<f32>,
    @location(3) world: vec3<f32>,
    @location(4) uv1: vec2<f32>,
};

@vertex
fn vs_mesh(in: MeshIn) -> MeshOut {
    var out: MeshOut;
    out.clip = g.view_proj * vec4<f32>(in.position, 1.0);
    out.normal = in.normal;
    out.uv = in.uv;
    let n_view = (g.view * vec4<f32>(in.normal, 0.0)).xyz;
    out.sphere_uv = n_view.xy * vec2<f32>(0.5, -0.5) + vec2<f32>(0.5, 0.5);
    out.world = in.position;
    out.uv1 = in.uv1.xy;
    return out;
}

@fragment
fn fs_mesh(in: MeshOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let light = g.light_color.rgb;

    var color = vec4<f32>(clamp(m.ambient.rgb + m.diffuse.rgb * light, vec3<f32>(0.0), vec3<f32>(1.0)), m.diffuse.a);

    let tex = textureSample(t_color, s_repeat, in.uv);
    color = color * mix(vec4<f32>(1.0), tex, m.params.z);

    let mode = m.params.y;
    let sph = textureSample(t_sphere, s_clamp, in.sphere_uv).rgb;
    let sub = textureSample(t_sphere, s_repeat, in.uv1).rgb;
    if mode > 2.5 {
        color = vec4<f32>(color.rgb * sub, color.a);
    } else if mode > 1.5 {
        color = vec4<f32>(color.rgb + sph, color.a);
    } else if mode > 0.5 {
        color = vec4<f32>(color.rgb * sph, color.a);
    }

    let facing = dot(n, -g.light_dir.xyz);
    let toon = textureSample(t_toon, s_clamp, vec2<f32>(0.0, 0.5 - facing * 0.5)).rgb;
    color = vec4<f32>(color.rgb * mix(vec3<f32>(1.0), toon, m.params.w), color.a);

    if m.specular.a > 0.0 {
        let to_eye = normalize(g.camera_pos.xyz - in.world);
        let half_vec = normalize(to_eye - g.light_dir.xyz);
        let s = pow(max(dot(half_vec, n), 0.0), m.specular.a);
        color = vec4<f32>(color.rgb + m.specular.rgb * light * s, color.a);
    }

    if color.a <= 0.0 {
        discard;
    }
    return color;
}

// Контур: оболочка, раздутая вдоль нормали на постоянную толщину в пикселях.
@vertex
fn vs_edge(in: MeshIn) -> @builtin(position) vec4<f32> {
    var clip = g.view_proj * vec4<f32>(in.position, 1.0);
    let n_clip = (g.view_proj * vec4<f32>(in.normal, 0.0)).xy;
    let n_screen = n_clip * g.viewport.xy;
    let len = length(n_screen);
    if len > 1e-6 {
        let px = m.params.x * in.edge_scale * g.viewport.z;
        let offset = (n_screen / len) * px * 2.0 / g.viewport.xy;
        clip = vec4<f32>(clip.xy + offset * clip.w, clip.z, clip.w);
    }
    return clip;
}

@fragment
fn fs_edge() -> @location(0) vec4<f32> {
    return m.edge_color;
}

struct LineIn {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
};

struct LineOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_line(in: LineIn) -> LineOut {
    var out: LineOut;
    out.clip = g.view_proj * vec4<f32>(in.position, 1.0);
    out.color = in.color;
    return out;
}

@fragment
fn fs_line(in: LineOut) -> @location(0) vec4<f32> {
    return in.color;
}

// Точка вершины: квадрат постоянного размера в пикселях.
struct PointIn {
    @location(0) position: vec3<f32>,
    @location(1) size: f32,
    @location(2) color: vec4<f32>,
};

@vertex
fn vs_point(in: PointIn, @builtin(vertex_index) corner: u32) -> LineOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0),
    );
    var out: LineOut;
    var clip = g.view_proj * vec4<f32>(in.position, 1.0);
    let offset = corners[corner] * in.size / g.viewport.xy;
    // Точка чуть придвинута к камере, чтобы не тонуть в поверхности, на которой лежит.
    clip = vec4<f32>(clip.xy + offset * clip.w, clip.z - 0.0002 * clip.w, clip.w);
    out.clip = clip;
    out.color = in.color;
    return out;
}
