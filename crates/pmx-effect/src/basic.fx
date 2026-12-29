// Обычный вид MMD: им рисуются материалы без эффекта и то, чего в эффекте нет.
float4x4 WorldViewProj : WORLDVIEWPROJECTION;
float4x4 World : WORLD;
float4x4 View : VIEW;
float4x4 LightWorldViewProj : WORLDVIEWPROJECTION < string Object = "Light"; >;
float3 LightDirection : DIRECTION < string Object = "Light"; >;
float3 LightColor : AMBIENT < string Object = "Light"; >;
float3 LightStraight : DIFFUSE < string Object = "Light"; >;
float3 LightGloss : SPECULAR < string Object = "Light"; >;
float3 Eye : POSITION < string Object = "Camera"; >;
float4 Diffuse : DIFFUSE < string Object = "Geometry"; >;
float3 Emissive : EMISSIVE < string Object = "Geometry"; >;
float3 Specular : SPECULAR < string Object = "Geometry"; >;
float Power : SPECULARPOWER < string Object = "Geometry"; >;
float4 EdgeColor : EDGECOLOR;
float4 GroundColor : GROUNDSHADOWCOLOR;
float4 AddTexture : ADDINGTEXTURE;
float4 MulTexture : MULTIPLYINGTEXTURE;
float4 AddSphere : ADDINGSPHERETEXTURE;
float4 MulSphere : MULTIPLYINGSPHERETEXTURE;
bool use_texture;
bool use_spheremap;
bool use_toon;
bool spadd;
bool subtex;
// У аксессуаров MMD свой свет.
bool sabi_accessory;
// Падает ли на материал чужая тень.
bool sabi_receives;
// Собственная тень MMD; `parthf` — её второй вид.
bool sabi_sun;
bool parthf;
float4 ToonColor : TOONCOLOR;

texture Picture : MATERIALTEXTURE;
texture SpherePicture : MATERIALSPHEREMAP;
texture ToonPicture : MATERIALTOONTEXTURE;
texture ShadowPicture : ZPLOT;
sampler Color = sampler_state { texture = <Picture>; MINFILTER = LINEAR; MAGFILTER = LINEAR; MIPFILTER = LINEAR; ADDRESSU = WRAP; ADDRESSV = WRAP; };
sampler Sphere = sampler_state { texture = <SpherePicture>; MINFILTER = LINEAR; MAGFILTER = LINEAR; MIPFILTER = LINEAR; ADDRESSU = WRAP; ADDRESSV = WRAP; };
sampler Toon = sampler_state { texture = <ToonPicture>; MINFILTER = LINEAR; MAGFILTER = LINEAR; MIPFILTER = NONE; ADDRESSU = CLAMP; ADDRESSV = CLAMP; };
sampler Shadow = sampler_state { texture = <ShadowPicture>; MINFILTER = POINT; MAGFILTER = POINT; MIPFILTER = NONE; ADDRESSU = CLAMP; ADDRESSV = CLAMP; };

struct Point {
    float4 clip : POSITION;
    float2 uv : TEXCOORD0;
    float3 normal : TEXCOORD1;
    float3 eye : TEXCOORD2;
    float2 sphere : TEXCOORD3;
    float4 light : TEXCOORD4;
    float2 uv1 : TEXCOORD5;
    // Аксессуары MMD освещает по вершинам, а не по точкам.
    float3 bright : TEXCOORD6;
    float3 gloss : TEXCOORD7;
};

Point ObjectVS(float4 position : POSITION, float3 normal : NORMAL, float2 uv : TEXCOORD0, float4 uv1 : TEXCOORD1) {
    Point o;
    o.clip = mul(position, WorldViewProj);
    o.uv = uv;
    o.normal = normalize(mul(normal, (float3x3)World));
    o.eye = Eye - mul(position, World).xyz;
    o.sphere = mul(o.normal, (float3x3)View).xy * float2(0.5, -0.5) + 0.5;
    o.light = mul(position, LightWorldViewProj);
    o.uv1 = uv1.xy;
    float straight = max(dot(o.normal, -LightDirection), 0);
    o.bright = saturate(Emissive + Diffuse.rgb * (LightColor + LightStraight * straight));
    float3 middle = normalize(normalize(o.eye) - LightDirection);
    o.gloss = Power > 0 && straight > 0 ? Specular * LightGloss * 0.1 * pow(max(dot(middle, o.normal), 0.0001), Power) : 0;
    return o;
}

float3 Tint(float3 color, float4 multiply, float4 add, float empty) {
    return lerp(empty.xxx, color * multiply.rgb + add.rgb, saturate(multiply.a + add.a));
}

float Lit(float4 at) {
    float3 p = at.xyz / at.w;
    float2 uv = p.xy * float2(0.5, -0.5) + 0.5;
    if (sabi_sun) {
        float over = max(p.z - tex2Dlod(Shadow, float4(uv, 0, 0)).r, 0);
        return any(saturate(uv) != uv) ? 1 : 1 - saturate(over * (parthf ? 8000 * uv.y : 1500) - 0.3);
    }
    float sum = 0;
    for (int x = -1; x <= 1; x++)
        for (int y = -1; y <= 1; y++)
            sum += tex2Dlod(Shadow, float4(uv + (float2(x, y) + 0.5) / 2048.0, 0, 0)).r >= p.z - 0.0008 ? 1 : 0;
    return any(abs(p.xy) >= 1) || p.z >= 1 ? 1 : sum / 9;
}

float4 ObjectPS(Point i, uniform bool shadowed) : COLOR {
    float3 n = normalize(i.normal);
    float open = shadowed && sabi_receives ? Lit(i.light) : 1;
    float4 color = float4(saturate(Emissive + Diffuse.rgb * LightColor), Diffuse.a);
    if (sabi_accessory) color.rgb = lerp(color.rgb, i.bright, open);
    float4 picture = tex2D(Color, i.uv);
    float3 sphere = tex2D(Sphere, subtex ? i.uv1 : i.sphere).rgb;
    if (use_texture) color *= float4(Tint(picture.rgb, MulTexture, AddTexture, 1), picture.a);
    if (use_spheremap) {
        if (spadd) color.rgb += Tint(sphere, MulSphere, AddSphere, 0);
        else color.rgb *= Tint(sphere, MulSphere, AddSphere, 1);
    }
    float facing = dot(n, -LightDirection);
    if (use_toon) {
        // С собственной тенью MMD не читает toon по точкам, а переходит к его нижнему цвету.
        if (shadowed) {
            open = min(saturate(facing * 3), open);
            color.rgb *= lerp(ToonColor.rgb, 1, open);
        } else color.rgb *= tex2D(Toon, float2(0, 0.5 - facing * 0.5)).rgb;
    }
    float3 middle = normalize(normalize(i.eye) - LightDirection);
    if (sabi_accessory) color.rgb += i.gloss * open;
    else if (Power > 0) color.rgb += Specular * LightColor * pow(max(dot(middle, n), 0.0001), Power) * open;
    // Без собственной тени MMD рисует не шейдером, и ярче белого точка не бывает; с ней — бывает, и её видят эффекты.
    return shadowed ? color : saturate(color);
}

float4 FlatVS(float4 position : POSITION) : POSITION { return mul(position, WorldViewProj); }
float4 EdgePS() : COLOR { return EdgeColor; }
float4 GroundPS() : COLOR { return GroundColor; }

// Сетка и оси.
void LineVS(float3 position : POSITION, float4 color : TEXCOORD0, out float4 clip : POSITION, out float4 paint : TEXCOORD0) {
    clip = mul(float4(position, 1), WorldViewProj);
    paint = color;
}
float4 LinePS(float4 color : TEXCOORD0) : COLOR { return color; }

// Картинка позади сцены.
texture ClothPicture;
sampler ClothView = sampler_state { texture = <ClothPicture>; MINFILTER = LINEAR; MAGFILTER = LINEAR; MIPFILTER = NONE; ADDRESSU = CLAMP; ADDRESSV = CLAMP; };
void ClothVS(float4 position : POSITION, float2 uv : TEXCOORD0, out float4 clip : POSITION, out float2 at : TEXCOORD0) {
    clip = position;
    at = uv;
}
float4 ClothPS(float2 uv : TEXCOORD0) : COLOR { return tex2D(ClothView, uv); }

void DepthVS(float4 position : POSITION, out float4 clip : POSITION, out float4 at : TEXCOORD0) {
    clip = mul(position, LightWorldViewProj);
    at = clip;
}
float4 DepthPS(float4 at : TEXCOORD0) : COLOR {
    float z = at.z / at.w;
    // Чем круче поверхность к свету, тем больше отступ: иначе она затеняла бы сама себя полосами.
    // MMD пишет глубину как есть.
    return float4(z + (sabi_sun ? 0 : 2 * max(abs(ddx(z)), abs(ddy(z)))), 0, 0, 1);
}

technique Object < string MMDPass = "object"; > {
    pass P { VertexShader = compile vs_3_0 ObjectVS(); PixelShader = compile ps_3_0 ObjectPS(false); }
}
technique ObjectShadowed < string MMDPass = "object_ss"; > {
    pass P { VertexShader = compile vs_3_0 ObjectVS(); PixelShader = compile ps_3_0 ObjectPS(true); }
}
technique Edge < string MMDPass = "edge"; > {
    pass P { VertexShader = compile vs_3_0 FlatVS(); PixelShader = compile ps_3_0 EdgePS(); }
}
technique Ground < string MMDPass = "shadow"; > {
    pass P { VertexShader = compile vs_3_0 FlatVS(); PixelShader = compile ps_3_0 GroundPS(); }
}
technique Depth < string MMDPass = "zplot"; > {
    pass P { AlphaBlendEnable = false; VertexShader = compile vs_3_0 DepthVS(); PixelShader = compile ps_3_0 DepthPS(); }
}
technique Lines < string MMDPass = "lines"; > {
    pass P { VertexShader = compile vs_3_0 LineVS(); PixelShader = compile ps_3_0 LinePS(); }
}
technique Cloth < string MMDPass = "cloth"; > {
    pass P { ZEnable = false; ZWriteEnable = false; CullMode = NONE; VertexShader = compile vs_3_0 ClothVS(); PixelShader = compile ps_3_0 ClothPS(); }
}
