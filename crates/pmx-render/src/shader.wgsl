// Отрисовка модели в стиле MikuMikuDance: расчёты идут в гамма-пространстве,
// как в оригинале, поэтому текстуры и цель отрисовки не sRGB.

struct Globals {
    view_proj: mat4x4<f32>,
    view: mat4x4<f32>,
    // xyz — направление, в котором летит свет.
    light_dir: vec4<f32>,
    light_color: vec4<f32>,
    camera_pos: vec4<f32>,
    // x, y — размер кадра в пикселях; z — толщина контура в пикселях на единицу; w — режим показа.
    viewport: vec4<f32>,
    // Вид из света для карты теней.
    shadow_view: mat4x4<f32>,
    // x — своя тень включена, y — длина нормалей, z — размер значка кости, w — значки как в PMX Editor.
    extra: vec4<f32>,
    ground_color: vec4<f32>,
    wire_color: vec4<f32>,
    // Место картинки позади сцены: угол и размер в долях экрана.
    backdrop: vec4<f32>,
    // Цвет нормалей; четвёртое число: 1 — без toon, 2 — без сфер, 3 — без обоих.
    normal_color: vec4<f32>,
    // Окружающий свет; четвёртое число — длина направления света, как её задали: PMX Editor её не выравнивает.
    ambient: vec4<f32>,
    // Тень PMX Editor: x — сила, y — запас глубины, z — включена, w — с размытием.
    shade: vec4<f32>,
    // xy — половина точки карты теней, растянутая размытием; z — вид собственной тени MMD, 0 — ровная карта.
    soft: vec4<f32>,
    // Прежний вид: x — цвет всей грани берётся у первой её вершины, y — освещение «DirectX», z — toon «Тип 2»,
    // w — во сколько раз контур толще обычного.
    old: vec4<f32>,
};

@group(0) @binding(0) var<uniform> g: Globals;

struct Material {
    diffuse: vec4<f32>,
    // rgb — цвет блика, a — степень.
    specular: vec4<f32>,
    // a — материал принимает чужую тень.
    ambient: vec4<f32>,
    edge_color: vec4<f32>,
    // x — толщина контура, y — режим сферы, z — есть текстура, w — есть toon.
    params: vec4<f32>,
    // Окраска картинок морфами: множитель и добавка для текстуры, сферы и toon.
    texture_mul: vec4<f32>,
    texture_add: vec4<f32>,
    sphere_mul: vec4<f32>,
    sphere_add: vec4<f32>,
    toon_mul: vec4<f32>,
    toon_add: vec4<f32>,
    // x — цвет вершин в доп. UV1, y — свет считается, как у аксессуара, z — объект участвует в собственной тени.
    more: vec4<f32>,
};

// Непрозрачность окраски сводит картинку к `empty` — цвету, который ничего не меняет.
fn tinted(color: vec3<f32>, multiply: vec4<f32>, add: vec4<f32>, empty: f32) -> vec3<f32> {
    return mix(vec3<f32>(empty), color * multiply.rgb + add.rgb, clamp(multiply.a + add.a, 0.0, 1.0));
}

@group(1) @binding(0) var<uniform> m: Material;
@group(1) @binding(1) var t_color: texture_2d<f32>;
@group(1) @binding(2) var t_sphere: texture_2d<f32>;
@group(1) @binding(3) var t_toon: texture_2d<f32>;
@group(1) @binding(4) var s_repeat: sampler;
@group(1) @binding(5) var s_clamp: sampler;

@group(2) @binding(0) var t_shadow: texture_depth_2d;
@group(2) @binding(1) var s_shadow: sampler_comparison;
// Где на экране своя тень: 1 — свет.
@group(2) @binding(2) var t_mask: texture_2d<f32>;
@group(2) @binding(3) var s_mask: sampler;

// Какая доля света дошла до точки: 1 — освещена, 0 — в тени.
// Глубина между четырьмя точками карты: MMD смешивает сами глубины, а не ответы «в тени или нет».
fn depth_between(at: vec2<f32>) -> f32 {
    let last = vec2<i32>(textureDimensions(t_shadow)) - 1;
    let place = at * vec2<f32>(last + 1) - 0.5;
    let corner = vec2<i32>(floor(place));
    let part = place - floor(place);
    let a = textureLoad(t_shadow, clamp(corner, vec2<i32>(0), last), 0);
    let b = textureLoad(t_shadow, clamp(corner + vec2<i32>(1, 0), vec2<i32>(0), last), 0);
    let c = textureLoad(t_shadow, clamp(corner + vec2<i32>(0, 1), vec2<i32>(0), last), 0);
    let d = textureLoad(t_shadow, clamp(corner + 1, vec2<i32>(0), last), 0);
    return mix(mix(a, b, part.x), mix(c, d, part.x), part.y);
}

fn lit(world: vec3<f32>) -> f32 {
    // Выключенная тень не должна ничего стоить: на слабых видеокартах девять выборок на точку заметны.
    if g.extra.x < 0.5 || m.ambient.a < 0.5 || m.more.z < 0.5 {
        return 1.0;
    }
    let seen = g.shadow_view * vec4<f32>(world, 1.0);
    let p = seen.xyz / seen.w;
    if any(abs(p.xy) >= vec2<f32>(1.0)) || (p.z >= 1.0 && g.soft.z < 0.5) {
        return 1.0;
    }
    let at = p.xy * vec2<f32>(0.5, -0.5) + vec2<f32>(0.5);
    if g.soft.z > 0.5 {
        let steep = select(1500.0, 8000.0 * at.y, g.soft.z > 1.5);
        let map = depth_between(at);
        return 1.0 - clamp(max(p.z - map, 0.0) * steep - 0.3, 0.0, 1.0);
    }
    var sum = 0.0;
    for (var x = -1; x <= 1; x++) {
        for (var y = -1; y <= 1; y++) {
            sum += textureSampleCompareLevel(t_shadow, s_shadow, at + vec2<f32>(f32(x), f32(y)) / f32(textureDimensions(t_shadow).x), p.z - 0.0008);
        }
    }
    return sum / 9.0;
}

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
    @location(4) uv1: vec4<f32>,
    // Цвета аксессуара на свету и в тени: MMD считает их по вершинам, а не по точкам.
    // В прежнем виде в первом из них цвет вершины, а ниже он же, один на всю грань.
    @location(5) bright: vec3<f32>,
    @location(6) gloss: vec3<f32>,
    @location(7) @interpolate(flat, first) facet: vec3<f32>,
};

// Цвет вершины по формулам PMX Editor: свет и блик складываются здесь же, а обрезает их уже точка экрана.
// `specular.a` — степень блика.
fn old_color(at: vec3<f32>, n: vec3<f32>, ambient: vec3<f32>, diffuse: vec3<f32>, specular: vec4<f32>) -> vec3<f32> {
    let light = g.light_color.rgb;
    let straight = max(dot(n, -g.light_dir.xyz), 0.0);
    let near = dot(n, normalize(normalize(g.camera_pos.xyz - at) - g.light_dir.xyz));
    var gloss = 0.0;
    if straight > 0.0 && near > 0.0 {
        gloss = straight * pow(near, specular.a);
    }
    if g.old.y > 0.5 {
        return 2.0 * (0.5 * straight * light + ambient) * diffuse * g.ambient.rgb + 0.25 * gloss * (specular.rgb + light) + 0.07;
    }
    return (ambient + diffuse * light) * g.ambient.rgb + 1.4 * gloss * specular.rgb * light + 0.07;
}

fn unit(v: vec3<f32>) -> vec3<f32> {
    return v / max(length(v), 1e-6);
}

fn mesh_vertex(in: MeshIn) -> MeshOut {
    var out: MeshOut;
    out.clip = g.view_proj * vec4<f32>(in.position, 1.0);
    out.normal = in.normal;
    out.uv = in.uv;
    let n_view = (g.view * vec4<f32>(in.normal, 0.0)).xyz;
    out.sphere_uv = n_view.xy * vec2<f32>(0.5, -0.5) + vec2<f32>(0.5, 0.5);
    out.world = in.position;
    out.uv1 = in.uv1;
    out.bright = vec3<f32>(0.0);
    out.gloss = vec3<f32>(0.0);
    out.facet = vec3<f32>(0.0);
    if g.extra.w > 0.5 {
        out.normal = unit(in.normal);
        out.bright = old_color(in.position, out.normal, m.ambient.rgb, m.diffuse.rgb, m.specular);
        out.facet = out.bright;
    } else if m.more.y > 0.5 {
        // Со всех сторон — цвет света за вычетом 77/256, остальное — белым по углу к свету. Числа сняты с оригинала.
        let n = normalize(in.normal);
        let straight = max(dot(n, -g.light_dir.xyz), 0.0);
        let shine = g.light_color.rgb - 77.0 / 256.0 + straight;
        out.bright = clamp(m.ambient.rgb + m.diffuse.rgb * shine, vec3<f32>(0.0), vec3<f32>(1.0));
        let half_vec = normalize(normalize(g.camera_pos.xyz - in.position) - g.light_dir.xyz);
        if m.specular.a > 0.0 && straight > 0.0 {
            out.gloss = m.specular.rgb * g.light_color.rgb * 0.1 * pow(max(dot(half_vec, n), 0.0), m.specular.a);
        }
    }
    return out;
}

@vertex
fn vs_mesh(in: MeshIn) -> MeshOut {
    return mesh_vertex(in);
}

// Материал из точек (PMX 2.1): квадрат в вершине, сторона — толщина контура в пикселях.
@vertex
fn vs_dot(in: MeshIn, @builtin(vertex_index) corner: u32) -> MeshOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0),
    );
    var out = mesh_vertex(in);
    let size = m.params.x * max(g.viewport.y / 900.0, 1.0);
    out.clip = vec4<f32>(out.clip.xy + corners[corner] * size / g.viewport.xy * out.clip.w, out.clip.zw);
    return out;
}

@fragment
fn fs_mesh(in: MeshOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let light = g.light_color.rgb;
    let paint = mix(vec4<f32>(1.0), in.uv1, m.more.x);

    // Режимы показа для правки: без света, нормали, клетка развёртки, гипс.
    let show = g.viewport.w;
    if show > 0.5 {
        let plain = mix(vec4<f32>(1.0), textureSample(t_color, s_repeat, in.uv), m.params.z);
        if show < 1.5 {
            return vec4<f32>(plain.rgb, plain.a * m.diffuse.a);
        }
        if show > 4.5 {
            return plain * m.diffuse * paint;
        }
        if show < 2.5 {
            return vec4<f32>(n * 0.5 + vec3<f32>(0.5), 1.0);
        }
        let shade = 0.45 + 0.55 * abs(dot(n, normalize(g.camera_pos.xyz - in.world)));
        if show < 3.5 {
            let cell = floor(in.uv * 16.0);
            let odd = abs((cell.x + cell.y) % 2.0);
            let tint = mix(vec3<f32>(0.95, 0.95, 0.95), vec3<f32>(0.25, 0.45, 0.75), odd);
            return vec4<f32>(tint * shade, 1.0);
        }
        return vec4<f32>(vec3<f32>(0.78, 0.77, 0.75) * shade, 1.0);
    }

    let open = lit(in.world);
    let accessory = m.more.y > 0.5;
    let shine = select(light, light - 77.0 / 256.0, accessory);
    // У PMX Editor цвет посчитан по вершинам вместе с бликом.
    let classic = g.extra.w > 0.5;
    let base = select(m.ambient.rgb * g.ambient.rgb + m.diffuse.rgb * shine, select(in.bright, in.facet, g.old.x > 0.5), classic);
    // Морф может поднять непрозрачность выше единицы. Как и цвет, она обрезается до умножения на картинку,
    // иначе полупрозрачные места картинки станут сплошными.
    var color = vec4<f32>(clamp(base, vec3<f32>(0.0), vec3<f32>(1.0)), clamp(m.diffuse.a, 0.0, 1.0));
    if accessory {
        color = vec4<f32>(mix(color.rgb, in.bright, open), color.a);
    }

    let picture = textureSample(t_color, s_repeat, in.uv);
    let tex = vec4<f32>(tinted(picture.rgb, m.texture_mul, m.texture_add, 1.0), picture.a);
    color = color * mix(vec4<f32>(1.0), tex, m.params.z);

    color = color * paint;

    let mode = select(m.params.y, 0.0, g.normal_color.w > 1.5);
    let empty = select(1.0, 0.0, mode > 1.5 && mode < 2.5);
    let sph = tinted(textureSample(t_sphere, s_clamp, in.sphere_uv).rgb, m.sphere_mul, m.sphere_add, empty);
    let sub = tinted(textureSample(t_sphere, s_repeat, in.uv1.xy).rgb, m.sphere_mul, m.sphere_add, 1.0);
    if mode > 2.5 {
        color = vec4<f32>(color.rgb * sub, color.a);
    } else if mode > 1.5 {
        color = vec4<f32>(color.rgb + sph, color.a);
    } else if mode > 0.5 {
        color = vec4<f32>(color.rgb * sph, color.a);
    }

    let old_shade = g.shade.z > 0.5 && m.ambient.a > 0.5 && !accessory;
    // С собственной тенью MMD не читает toon по точкам, а переходит к его нижнему цвету: и в тени, и на отвёрнутом от света.
    let to_light = -g.light_dir.xyz * select(1.0, g.ambient.w, classic);
    let facing = dot(select(n, in.normal, classic), to_light);
    // Материал, который чужую тень не принимает, рисуется так же — просто на него ничего не падает.
    let shadowed = g.extra.x > 0.5 && m.more.z > 0.5 && !accessory;
    let reached = select(open, min(clamp(facing * 3.0, 0.0, 1.0), open), shadowed);
    let slope = 0.5 - facing * 0.5;
    let down = select(slope, slope * slope, classic && g.old.z > 0.5);
    let ramp = textureSample(t_toon, s_clamp, vec2<f32>(select(0.0, in.uv.x, classic), select(down, 1.0, shadowed))).rgb;
    let toon = mix(tinted(ramp, m.toon_mul, m.toon_add, 1.0), vec3<f32>(1.0), select(0.0, reached, shadowed));
    let tooned = select(m.params.w, 0.0, fract(g.normal_color.w * 0.5) > 0.25);
    if old_shade {
        // Чем ярче свет, тем темнее тень. Без toon она убавляет яркость, не трогая оттенка, с ним — ведёт к его нижнему цвету.
        let gray = vec3<f32>(0.299, 0.587, 0.114);
        let dark = g.shade.x * dot(light, gray) * (1.0 - textureSampleLevel(t_mask, s_mask, (in.clip.xy - 0.5 - 0.5 * g.shade.w) / g.viewport.xy, 0.0).r);
        let bottom = tinted(textureSampleLevel(t_toon, s_clamp, vec2<f32>(0.0, 1.0), 0.0).rgb, m.toon_mul, m.toon_add, 1.0);
        let painted = mix(color.rgb, color.rgb * bottom, 4.0 * dark);
        color = vec4<f32>(max(mix(color.rgb - dot(color.rgb, gray) * dark, painted, tooned), vec3<f32>(0.0)), color.a);
    } else {
        color = vec4<f32>(color.rgb * mix(vec3<f32>(1.0), toon, tooned), color.a);
    }

    if accessory {
        color = vec4<f32>(color.rgb + in.gloss * open, color.a);
    } else if m.specular.a > 0.0 && !classic {
        let to_eye = normalize(g.camera_pos.xyz - in.world);
        let half_vec = normalize(to_eye - g.light_dir.xyz);
        let s = pow(max(dot(half_vec, n), 0.0), m.specular.a);
        color = vec4<f32>(color.rgb + m.specular.rgb * light * reached * s, color.a);
    }

    if color.a <= 0.0 {
        discard;
    }
    return color;
}

// Контур: оболочка, раздутая вдоль нормали на постоянную толщину в пикселях.
// У PMX Editor толщина своя в пространстве и растёт с корнем расстояния: вблизи контур на экране толще.
@vertex
fn vs_edge(in: MeshIn) -> @builtin(position) vec4<f32> {
    if g.extra.w > 0.5 {
        let size = m.params.x * in.edge_scale * g.old.w * 0.015 * sqrt(0.1 * distance(g.camera_pos.xyz, in.position));
        return g.view_proj * vec4<f32>(in.position + in.normal * size, 1.0);
    }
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

// Развёртка: в красном и синем каналах лежат её координаты.
@fragment
fn fs_uv(in: LineOut) -> @location(0) vec4<f32> {
    let at = in.color.rb;
    return vec4<f32>(at.x, (1.0 - at.x) * (1.0 - at.y), at.y, 1.0);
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

// Рёбра граней: те же вершины, что у поверхности, чуть ближе к камере.
@vertex
fn vs_wire(in: MeshIn) -> LineOut {
    var out: LineOut;
    // В прежнем виде рёбра только что не тонут в своих гранях: дальние не просвечивают.
    let lift = mix(0.0001, 0.00001, g.extra.w);
    let clip = g.view_proj * vec4<f32>(in.position, 1.0);
    out.clip = vec4<f32>(clip.xy, clip.z - lift * clip.w, clip.w);
    out.color = g.wire_color;
    if g.extra.w > 0.5 {
        // PMX Editor рисует рёбра материалом такого цвета: свет падает и на них.
        let lit = old_color(in.position, unit(in.normal), g.wire_color.rgb, g.wire_color.rgb, vec4<f32>(0.0, 0.0, 0.0, 1.0));
        out.color = vec4<f32>(lit, g.wire_color.a);
    }
    return out;
}

// Нормаль: отрезок от вершины заданной длины.
@vertex
fn vs_normal(in: MeshIn, @builtin(vertex_index) end: u32) -> LineOut {
    var out: LineOut;
    out.clip = g.view_proj * vec4<f32>(in.position + in.normal * g.extra.y * f32(end), 1.0);
    out.color = vec4<f32>(g.normal_color.rgb, 1.0);
    return out;
}

// Тень на полу: модель, сплющенная вдоль света в плоскость Y = 0 и поднятая на `above`.
fn on_ground(in: MeshIn, height: f32, above: f32) -> LineOut {
    var out: LineOut;
    let flat_point = in.position - g.light_dir.xyz * (height / g.light_dir.y);
    out.clip = g.view_proj * vec4<f32>(flat_point.x, above, flat_point.z, 1.0);
    out.color = g.ground_color;
    return out;
}

@vertex
fn vs_ground(in: MeshIn) -> LineOut {
    return on_ground(in, max(in.position.y, 0.0), 0.0);
}

// В сцене, как в MMD, точки ниже пола проецируются по той же прямой, что и остальные.
@vertex
fn vs_ground_scene(in: MeshIn) -> LineOut {
    return on_ground(in, in.position.y, g.old.x);
}

// Контур MMD — раздутая модель, и тень на пол бросает тоже она.
@vertex
fn vs_ground_edge(in: MeshIn) -> LineOut {
    let up = vec3<f32>(g.view_proj[0].y, g.view_proj[1].y, g.view_proj[2].y);
    let pixel = 2.0 * (g.view_proj * vec4<f32>(in.position, 1.0)).w / (length(up) * g.viewport.y);
    var swollen = in;
    swollen.position += in.normal * m.params.x * in.edge_scale * g.viewport.z * abs(pixel);
    return on_ground(swollen, swollen.position.y, g.old.x);
}

struct Painted {
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
};

// Глубина тени берётся из уравнения пола, поэтому у всех её граней она в пикселе
// одна и та же, и каждый пиксель красится один раз: тень можно делать прозрачной.
@fragment
fn fs_ground_once(in: LineOut) -> Painted {
    let at = in.clip.xy / g.viewport.xy * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0);
    var out: Painted;
    out.color = in.color;
    out.depth = clamp(dot(g.backdrop.xyz, vec3<f32>(at, 1.0)), 0.0, 1.0);
    return out;
}

// Карта теней MMD: Direct3D 9 считает точку картинки в её углу, а не в середине, и карта сдвинута на полточки.
@vertex
fn vs_sun(in: MeshIn) -> @builtin(position) vec4<f32> {
    let seen = g.shadow_view * vec4<f32>(in.position, 1.0);
    return seen + vec4<f32>(vec2<f32>(g.soft.x, -g.soft.x) * seen.w, 0.0, 0.0);
}

@vertex
fn vs_shadow(in: MeshIn) -> @builtin(position) vec4<f32> {
    return g.shadow_view * vec4<f32>(in.position, 1.0);
}

// Доля из шестнадцати точек карты теней вокруг места, до которых дошёл свет.
fn old_lit(world: vec3<f32>) -> f32 {
    let p = (g.shadow_view * vec4<f32>(world, 1.0)).xyz;
    if any(abs(p.xy) >= vec2<f32>(1.0)) || p.z >= 1.0 {
        return 1.0;
    }
    let at = p.xy * vec2<f32>(0.5, -0.5) + vec2<f32>(0.5);
    let size = vec2<f32>(textureDimensions(t_shadow));
    let near = p.z - g.shade.y;
    if g.shade.w < 0.5 {
        return select(0.0, 1.0, textureLoad(t_shadow, vec2<i32>(at * size), 0) >= near);
    }
    var steps = array<f32, 4>(-2.0, -1.0, 1.0, 2.0);
    var open = 0.0;
    for (var y = 0; y < 4; y++) {
        for (var x = 0; x < 4; x++) {
            let there = clamp((at + vec2<f32>(steps[x], steps[y]) * g.soft.xy) * size, vec2<f32>(0.0), size - 1.0);
            open += select(0.0, 1.0, textureLoad(t_shadow, vec2<i32>(there), 0) >= near);
        }
    }
    return open / 16.0;
}

// Где на экране своя тень модели.
@fragment
fn fs_shade_mask(in: MeshOut) -> @location(0) vec4<f32> {
    let alpha = mix(1.0, textureSample(t_color, s_repeat, in.uv).a, m.params.z);
    if alpha <= 0.0 {
        discard;
    }
    return vec4<f32>(old_lit(in.world));
}

struct FloorOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
};

// Пол, на который падает тень: сто на сто единиц.
@vertex
fn vs_floor_shadow(@builtin(vertex_index) i: u32) -> FloorOut {
    let corner = vec2<f32>(f32((0x1au >> i) & 1u), f32((0x34u >> i) & 1u)) * 100.0 - 50.0;
    var out: FloorOut;
    out.world = vec3<f32>(corner.x, 0.0, corner.y);
    out.clip = g.view_proj * vec4<f32>(out.world, 1.0);
    return out;
}

@fragment
fn fs_floor_shadow(in: FloorOut) -> @location(0) vec4<f32> {
    let dark = 1.0 - old_lit(in.world);
    if dark <= 0.0 {
        discard;
    }
    return vec4<f32>(g.ground_color.rgb, g.ground_color.a * dark);
}

struct MapOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

// Карта теней: правая верхняя четверть вида; углы нумеруются построчно снизу.
fn map_corner(n: u32) -> MapOut {
    let at = vec2<f32>(f32(n & 1u), f32(n >> 1u));
    var out: MapOut;
    out.clip = vec4<f32>(at, 0.0, 1.0);
    out.uv = vec2<f32>(at.x, 1.0 - at.y);
    return out;
}

@vertex
fn vs_shadow_map(@builtin(vertex_index) i: u32) -> MapOut {
    var corners = array<u32, 6>(0u, 1u, 2u, 2u, 1u, 3u);
    return map_corner(corners[i]);
}

// В режимах сетки от двух её треугольников остаются рёбра.
@vertex
fn vs_shadow_map_wire(@builtin(vertex_index) i: u32) -> MapOut {
    var corners = array<u32, 10>(0u, 1u, 1u, 3u, 3u, 2u, 2u, 0u, 1u, 2u);
    return map_corner(corners[i]);
}

// У Direct3D 9 карта одноцветная: недостающие зелёный и синий читаются единицей.
@fragment
fn fs_shadow_map(in: MapOut) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(t_shadow));
    let at = clamp(vec2<i32>(in.uv * vec2<f32>(size)), vec2<i32>(0), size - 1);
    return vec4<f32>(textureLoad(t_shadow, at, 0), 1.0, 1.0, 1.0);
}

struct Whole {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

// Картинка на весь кадр, растянутая под его размер.
@vertex
fn vs_whole(@builtin(vertex_index) i: u32) -> Whole {
    var out: Whole;
    out.uv = vec2<f32>(f32(i & 1u) * 2.0, f32(i >> 1u) * 2.0);
    out.clip = vec4<f32>(out.uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    return out;
}

@fragment
fn fs_whole(in: Whole) -> @location(0) vec4<f32> {
    return textureSampleLevel(t_picture, s_picture, in.uv, 0.0);
}

// Готовая картинка вместо поверхности модели: её нарисовали эффекты.
@group(1) @binding(0) var t_picture: texture_2d<f32>;
@group(1) @binding(1) var s_picture: sampler;

@vertex
fn vs_picture(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    // Один треугольник, накрывающий весь кадр.
    return vec4<f32>(f32(i & 1u) * 4.0 - 1.0, f32(i >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_picture(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(textureSample(t_picture, s_picture, at.xy / g.viewport.xy).rgb, 1.0);
}

// Самая дальняя глубина на весь кадр, цвет не меняется.
struct Far {
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
};

@vertex
fn vs_far(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i & 1u) * 4.0 - 1.0, f32(i >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_far() -> Far {
    return Far(vec4<f32>(0.0), 1.0);
}

struct Backdrop {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

// Картинка позади сцены: прямоугольник в заданном месте кадра.
@vertex
fn vs_backdrop(@builtin(vertex_index) corner: u32) -> Backdrop {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    var out: Backdrop;
    out.uv = corners[corner];
    out.clip = vec4<f32>(g.backdrop.xy + out.uv * g.backdrop.zw, 0.0, 1.0);
    return out;
}

@fragment
fn fs_backdrop(in: Backdrop) -> @location(0) vec4<f32> {
    return vec4<f32>(textureSampleLevel(t_picture, s_picture, in.uv, 0.0).rgb, 1.0);
}

// Только глубина: чтобы сетка и точки прятались за моделью, которую нарисовал эффект.
@vertex
fn vs_flat(in: MeshIn) -> @builtin(position) vec4<f32> {
    return g.view_proj * vec4<f32>(in.position, 1.0);
}

@fragment
fn fs_nothing() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0);
}

// Кость: луч к хвосту и значок в начале. Размеры — в пикселях, от расстояния не зависят.
struct BoneIn {
    @location(0) head: vec3<f32>,
    @location(1) kind: f32,
    @location(2) tail: vec3<f32>,
    @location(3) fill: f32,
    @location(4) color: vec4<f32>,
    @location(5) rim: vec4<f32>,
};

struct BoneOut {
    @builtin(position) clip: vec4<f32>,
    // Место внутри фигуры: у луча — вдоль него и поперёк, у значка — от середины.
    @location(0) at: vec2<f32>,
    // Вид значка, длина луча, его ширина в начале, заливка.
    @location(1) @interpolate(flat) shape: vec4<f32>,
    @location(2) @interpolate(flat) color: vec4<f32>,
    @location(3) @interpolate(flat) rim: vec4<f32>,
};

fn bone_corner(corner: u32) -> vec2<f32> {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    return corners[corner];
}

@vertex
fn vs_bone_beam(in: BoneIn, @builtin(vertex_index) corner: u32) -> BoneOut {
    var out: BoneOut;
    out.clip = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    out.color = in.color;
    out.rim = in.rim;
    var a = g.view_proj * vec4<f32>(in.head, 1.0);
    var b = g.view_proj * vec4<f32>(in.tail, 1.0);
    if a.z <= 0.0 && b.z <= 0.0 && g.extra.w < 0.5 {
        return out;
    }
    if g.extra.w > 0.5 {
        // PMX Editor не рисует луч, если начало вне глубины кадра или хвост между глазом и ближней плоскостью.
        // Хвост за спиной он проецирует как есть, на другую сторону экрана.
        if a.z < 0.0 || a.z > a.w || b.z / b.w < 0.0 {
            return out;
        }
    } else if a.z <= 0.0 {
        // Конец за спиной камеры подтягивается к ближней плоскости.
        a = mix(a, b, a.z / (a.z - b.z) + 0.0001);
    } else if b.z <= 0.0 {
        b = mix(b, a, b.z / (b.z - a.z) + 0.0001);
    }
    let half_view = g.viewport.xy * 0.5;
    let from_px = a.xy / a.w * half_view;
    let along = b.xy / b.w * half_view - from_px;
    let reach = length(along);
    if reach < 1.0 {
        return out;
    }
    let width = min(g.extra.z, reach);
    let dir = along / reach;
    let c = bone_corner(corner);
    let at = vec2<f32>(mix(-2.0, reach + 2.0, c.x), c.y * (width * 0.5 + 2.0));
    out.clip = vec4<f32>((from_px + dir * at.x + vec2<f32>(-dir.y, dir.x) * at.y) / half_view, 0.0, 1.0);
    out.at = at;
    out.shape = vec4<f32>(in.kind, reach, width, in.fill);
    return out;
}

@fragment
fn fs_bone_beam(in: BoneOut) -> @location(0) vec4<f32> {
    // Вид «скрытая» луча не имеет.
    if in.shape.x > 4.5 {
        discard;
    }
    let half_width = in.shape.z * 0.5;
    let slope = half_width / in.shape.y;
    let edge = (half_width - slope * in.at.x - abs(in.at.y)) / sqrt(1.0 + slope * slope);
    let started = clamp(in.at.x + 0.5, 0.0, 1.0);
    let thick = max(g.extra.z * 0.1, 1.0);
    let filled = in.shape.w * (1.0 - g.extra.w);
    let line = clamp(thick * 0.5 + 0.5 - abs(edge), 0.0, 1.0) * started;
    let inside = clamp(edge + 0.5, 0.0, 1.0) * started;
    // У звеньев IK луч оранжевый, пока кость не выбрана.
    let own = select(in.color, in.rim, in.shape.x > 2.5 && in.shape.x < 3.5 && in.shape.w < 0.3);
    return vec4<f32>(own.rgb, max(line, inside * filled) * own.a);
}

@vertex
fn vs_bone_icon(in: BoneIn, @builtin(vertex_index) corner: u32) -> BoneOut {
    var out: BoneOut;
    out.color = in.color;
    out.rim = in.rim;
    let clip = g.view_proj * vec4<f32>(in.head, 1.0);
    let c = bone_corner(corner);
    let at = vec2<f32>(c.x * 2.0 - 1.0, c.y) * (g.extra.z * 0.5 + 2.0);
    // Точка за камерой так и остаётся отсечённой: поправка умножена на её же w.
    // Рисунок прежнего вида ложится точка в точку, без сдвига кадра на полточки.
    let moved = at + vec2<f32>(-0.5, 0.5) * g.extra.w;
    out.clip = vec4<f32>(clip.xy + moved / (g.viewport.xy * 0.5) * clip.w, clip.zw);
    out.at = at;
    out.shape = vec4<f32>(in.kind, 0.0, 0.0, in.fill);
    return out;
}

// Клетка значка прежнего вида: место от 0 до 9, счёт сверху слева.
fn old_icon(cell: vec2<f32>, kind: u32, in: BoneOut) -> vec4<f32> {
    let p = cell - 4.5;
    let far = max(abs(p.x), abs(p.y));
    let own = vec4<f32>(in.color.rgb, 1.0);
    let rim = vec4<f32>(in.rim.rgb, 1.0);
    if kind == 1u || kind == 2u {
        // Квадрат в рамке, сдвинутый на полклетки к верхнему левому углу.
        let core = max(abs(p.x + 0.5), abs(p.y + 0.5)) < 2.5;
        if far > 4.0 || core {
            return own;
        }
        return select(vec4<f32>(0.0), rim, kind == 2u);
    }
    let d = length(p);
    if d > 4.2 && d < 4.8 {
        return rim;
    }
    var core = far < 2.0;
    if kind == 4u {
        core = abs(p.x) == abs(p.y) && far < 4.0;
    } else if kind == 5u {
        // Кружок внутри чуть вытянут вправо и вниз.
        let corner = p.x > 1.0 && p.y > 1.0;
        core = select((d > 2.0) && (d < 2.6), (d > 2.8) && (d < 3.0), corner);
    }
    return select(vec4<f32>(0.0), own, core);
}

@fragment
fn fs_bone_icon(in: BoneOut) -> @location(0) vec4<f32> {
    let kind = u32(in.shape.x + 0.5);
    let r = g.extra.z * 0.5;
    let thick = max(g.extra.z * 0.12, 1.0);
    let p = abs(in.at);
    let d = select(length(in.at), max(p.x, p.y), kind == 1u || kind == 2u);
    let body = clamp(r + 0.5 - d, 0.0, 1.0);
    let ring = body * (1.0 - clamp(r - thick + 0.5 - d, 0.0, 1.0));
    var core = clamp(r * 0.52 + 0.5 - d, 0.0, 1.0);
    if kind == 4u {
        core = clamp(thick * 0.5 + 0.5 - abs(p.x - p.y) * 0.7071, 0.0, 1.0) * body;
    } else if kind == 5u {
        core = core * (1.0 - clamp(r * 0.52 - thick + 0.5 - d, 0.0, 1.0));
    }
    if g.extra.w > 0.5 {
        // Значки PMX Editor: рисунок из 10×10 клеток, сглаженный между клетками. Прозрачные клетки чёрные,
        // поэтому край значка, попавшего между точками экрана, темнеет.
        let unit = g.extra.z * 0.1;
        let place = vec2<f32>(5.0 + in.at.x / unit, 5.0 - in.at.y / unit);
        if any(place < vec2<f32>(0.0)) || any(place > vec2<f32>(10.0)) {
            discard;
        }
        let cell = clamp(place - 0.5, vec2<f32>(0.0), vec2<f32>(9.0));
        let low = floor(cell);
        let high = min(low + 1.0, vec2<f32>(9.0));
        let part = cell - low;
        let top = mix(old_icon(low, kind, in), old_icon(vec2<f32>(high.x, low.y), kind, in), part.x);
        let bottom = mix(old_icon(vec2<f32>(low.x, high.y), kind, in), old_icon(high, kind, in), part.x);
        return mix(top, bottom, part.y);
    }
    // Тёмная подложка отделяет значок от светлой и пёстрой модели.
    var ground = vec4<f32>(0.05, 0.06, 0.09, 0.6);
    var border = in.rim;
    if kind == 2u {
        ground = in.rim;
        border = in.color;
    }
    let shadow = clamp(r + 1.5 - d, 0.0, 1.0) * 0.6;
    var out = vec4<f32>(0.05, 0.06, 0.09, shadow);
    out = mix(out, ground, body);
    out = mix(out, vec4<f32>(border.rgb, 1.0), ring);
    out = mix(out, vec4<f32>(in.color.rgb, 1.0), core);
    return out;
}
