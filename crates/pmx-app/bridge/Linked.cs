// Прежний вид модели, где части ссылаются друг на друга сами, а не номерами (`IPEXPmd`).
// Он получается из вида с номерами и записывается обратно через него же.
using System;
using System.Collections;
using System.Collections.Generic;
using System.Drawing;
using System.Linq;
using PEPlugin.Pmd;
using PEPlugin.Pmx;
using PEPlugin.SDX;
using PXCPlugin;

static class Linked
{
    /// Номер, которому в модели ничего не соответствовало: пока ссылки нет, он возвращается как был.
    const string WAS = "#";

    /// Тот же объект другого вида: общие свойства и происхождение сохраняются.
    static T Twin<T>(object item) where T : class
    {
        var from = Fake.Of(item);
        object proxy = Fake.Data(typeof(T));
        var to = Fake.Of(proxy);
        to.Origin = from.Origin;
        foreach (var property in from.Kind.GetProperties().Where(p => !p.PropertyType.IsGenericType)) to.Values[property.Name] = Fake.Copy(from.Get(property.Name));
        return (T)proxy;
    }

    static void Refer<T>(object item, string name, IList<T> list, int index, bool zero = true) where T : class
    {
        var values = Fake.Of(item).Values;
        bool known = index >= (zero ? 0 : 1) && index < list.Count;
        values[name] = known ? list[index] : null;
        if (!known) values[name + WAS] = index;
    }

    /// Список частей из номеров. Чужие строки рамки (отрицательные номера) в нём не видны, но вместе с порядком запоминаются.
    static void Refer<T, O>(object item, string name, IList<int> numbers, IList<T> own, IList<O> other) where T : class where O : class
    {
        var values = Fake.Of(item).Values;
        var all = numbers.Select(n => n >= 0 ? (n < own.Count ? (object)own[n] : null) : -n - 1 < other.Count ? other[-n - 1] : null).Where(x => x != null).ToArray();
        values[name] = all.OfType<T>().ToList();
        values[name + WAS] = all;
    }

    /// Обратно в номера: если плагин свой список не менял, строки стоят как стояли, иначе чужие идут после его.
    static List<int> Numbered<T>(object item, string name, IList<T> now, Func<object, string, int, int> own, Func<object, string, int, int> other)
    {
        object was;
        var all = Fake.Of(item).Values.TryGetValue(name + WAS, out was) ? (object[])was : new object[0];
        var mine = now.Cast<object>().ToArray();
        // Часть, которую удалили из модели, пропадает и отсюда.
        var left = all.Where(x => (x is T ? own : other)(x, null, -1) >= 0).ToArray();
        var foreign = left.Where(x => !(x is T));
        var order = left.OfType<T>().Cast<object>().SequenceEqual(mine) ? left : mine.Concat(foreign);
        return order.Select(x => x is T ? own(x, null, 0) : -other(x, null, 0) - 1).ToList();
    }

    /// Новая модель: десять обычных мультяшных теней и больше ничего.
    public static IPEXPmd Make(object[] a)
    {
        var table = new Dictionary<string, Func<object[], object>>();
        var fake = Fake.Item(typeof(IPEXPmd), table);
        var pex = (IPEXPmd)fake.GetTransparentProxy();
        var shapes = new Shapes(pex);
        table["get_Primitive"] = x => shapes;
        table["ToPmd"] = table["ConvertToBasePmd"] = x => ToPmd(pex);
        table["FromPmd"] = table["ConvertFromBasePmd"] = x => { Fill(fake, (IPEPmd)x[0]); return null; };
        table["Normalize"] = x => { Normalize(pex); return null; };
        table["Clone"] = x => Copy(fake);
        if (a.Length > 0) { Fill(fake, (IPEPmd)a[0]); return pex; }
        pex.Header = (IPEHeader)Fake.Fresh(typeof(IPEHeader));
        fake.Values["ToonName"] = Enumerable.Range(1, 10).Select(i => "toon" + i.ToString("00") + ".bmp").ToArray();
        return pex;
    }

    /// Копия — со своими списками, но с теми же частями в них.
    static IPEXPmd Copy(Fake fake)
    {
        var next = Make(new object[0]);
        var to = Fake.Of(next);
        to.Origin = fake.Origin;
        foreach (var property in fake.Kind.GetProperties().Where(p => p.Name != "Primitive"))
        {
            object value = fake.Get(property.Name);
            var list = value as IList;
            to.Values[property.Name] = list == null || value is Array ? Fake.Copy(value) : Activator.CreateInstance(value.GetType(), value);
        }
        object frame;
        if (fake.Values.TryGetValue("FrameExpression" + WAS, out frame)) to.Values["FrameExpression" + WAS] = frame;
        return next;
    }

    static void Fill(Fake to, IPEPmd pmd)
    {
        var bones = pmd.Bone.Select(Twin<IPEXBone>).ToList();
        for (int i = 0; i < bones.Count; i++)
        {
            var from = pmd.Bone[i];
            Refer(bones[i], "Parent", bones, from.Parent);
            // В PMD нулевой номер значил «никуда»; последняя кость цепочки и её звенья знают и нулевую.
            Refer(bones[i], "To", bones, from.To, false);
            if (from.Kind == BoneKind.RotateRatio) { Refer(bones[i], "IKParent", bones, -1); bones[i].RotationRatio = from.IKParent; }
            else Refer(bones[i], "IKParent", bones, from.IKParent, from.Kind == BoneKind.IKLink || from.Kind == BoneKind.IKTo);
        }
        var vertices = pmd.Vertex.Select(Twin<IPEXVertex>).ToList();
        for (int i = 0; i < vertices.Count; i++)
        {
            Refer(vertices[i], "Bone1", bones, pmd.Vertex[i].Bone1);
            Refer(vertices[i], "Bone2", bones, pmd.Vertex[i].Bone2);
        }
        var materials = pmd.Material.Select(Twin<IPEXMaterial>).ToList();
        int corner = 0;
        for (int i = 0; i < materials.Count; i++)
        {
            int end = Math.Min(pmd.Face.Count, corner + pmd.Material[i].FaceVertexCount);
            for (; corner + 2 < end; corner += 3)
            {
                int a = pmd.Face[corner], b = pmd.Face[corner + 1], c = pmd.Face[corner + 2];
                if (Math.Min(a, Math.Min(b, c)) >= 0 && Math.Max(a, Math.Max(b, c)) < vertices.Count) materials[i].Faces.Add(Face(vertices[a], vertices[b], vertices[c]));
            }
            corner = end;
        }
        Func<int, IPEXBone> bone = i => i >= 0 && i < bones.Count ? bones[i] : null;
        var chains = new List<IPEXIK>();
        foreach (var from in pmd.IK.Where(k => bone(k.IK) != null && bone(k.Target) != null))
        {
            var chain = Twin<IPEXIK>(from);
            chain.IK = bone(from.IK);
            chain.Target = bone(from.Target);
            Fake.Of(chain).Values["Links"] = from.Links.Select(bone).Where(b => b != null).ToList();
            chains.Add(chain);
        }
        var morphs = new List<IPEXExpression>();
        foreach (var from in pmd.Expression)
        {
            var morph = Twin<IPEXExpression>(from);
            var offsets = new List<IPEXExpressionOffset>();
            foreach (var o in from.Offsets.Where(o => o.Index >= 0 && o.Index < vertices.Count))
            {
                var offset = Twin<IPEXExpressionOffset>(o);
                offset.Vertex = vertices[o.Index];
                offsets.Add(offset);
            }
            Fake.Of(morph).Values["Offsets"] = offsets;
            morphs.Add(morph);
        }
        var frames = new List<IPEXFrameBone>();
        foreach (var from in pmd.FrameBone)
        {
            var frame = Twin<IPEXFrameBone>(from);
            Refer(frame, "Bones", from.Bones, bones, morphs);
            frames.Add(frame);
        }
        var bodies = pmd.Body.Select(Twin<IPEXBody>).ToList();
        for (int i = 0; i < bodies.Count; i++) Refer(bodies[i], "Bone", bones, pmd.Body[i].Bone);
        var joints = pmd.Joint.Select(Twin<IPEXJoint>).ToList();
        for (int i = 0; i < joints.Count; i++)
        {
            Refer(joints[i], "BodyA", bodies, pmd.Joint[i].BodyA);
            Refer(joints[i], "BodyB", bodies, pmd.Joint[i].BodyB);
        }
        to.Origin = Fake.Of(pmd).Origin;
        var values = to.Values;
        values["Header"] = pmd.Header.Clone();
        values["Vertex"] = vertices; values["Material"] = materials; values["Bone"] = bones; values["IK"] = chains; values["Expression"] = morphs;
        Refer(to.GetTransparentProxy(), "FrameExpression", pmd.FrameExpression, morphs, bones);
        values["FrameBone"] = frames; values["ToonName"] = pmd.ToonName.Clone(); values["Body"] = bodies; values["Joint"] = joints;
        values["FilePath"] = pmd.FilePath;
    }

    public static IPEXFace Face(IPEXVertex a, IPEXVertex b, IPEXVertex c)
    {
        var face = (IPEXFace)Fake.Data(typeof(IPEXFace));
        face.Vertex1 = a; face.Vertex2 = b; face.Vertex3 = c;
        return face;
    }

    /// Ссылку мимо модели заменить на `first`; ту, которой и не было, оставить.
    static void Mend(object item, string name, HashSet<object> known, object first)
    {
        var fake = Fake.Of(item);
        object now = fake.Get(name);
        if (now != null ? !known.Contains(now) : !fake.Values.ContainsKey(name + WAS)) fake.Values[name] = first;
    }

    static void Drop<T>(IList<T> list, Func<T, bool> good) { for (int i = list.Count - 1; i >= 0; i--) if (!good(list[i])) list.RemoveAt(i); }

    /// Убрать ссылки на части, которых в модели нет.
    static void Normalize(IPEXPmd pex)
    {
        var vertices = new HashSet<object>(pex.Vertex); var bones = new HashSet<object>(pex.Bone);
        var bodies = new HashSet<object>(pex.Body); var morphs = new HashSet<object>(pex.Expression);
        object bone = pex.Bone.FirstOrDefault(), body = pex.Body.FirstOrDefault();
        foreach (var m in pex.Material) Drop(m.Faces, f => new[] { f.Vertex1, f.Vertex2, f.Vertex3 }.All(v => v != null && vertices.Contains(v)));
        foreach (var m in pex.Expression) Drop(m.Offsets, o => o.Vertex != null && vertices.Contains(o.Vertex));
        foreach (var v in pex.Vertex) { Mend(v, "Bone1", bones, bone); Mend(v, "Bone2", bones, bone); }
        foreach (var b in pex.Bone)
        {
            if (b.Parent != null && !bones.Contains(b.Parent)) b.Parent = null;
            Mend(b, "To", bones, bone); Mend(b, "IKParent", bones, bone);
        }
        Drop(pex.IK, k => k.IK != null && k.Target != null && bones.Contains(k.IK) && bones.Contains(k.Target));
        foreach (var k in pex.IK) Drop(k.Links, b => b != null && bones.Contains(b));
        foreach (var f in pex.FrameBone) Drop(f.Bones, b => b != null && bones.Contains(b));
        foreach (var b in pex.Body) if (b.Bone != null && !bones.Contains(b.Bone)) b.Bone = null;
        Drop(pex.FrameExpression, m => m != null && morphs.Contains(m));
        foreach (var j in pex.Joint) { Mend(j, "BodyA", bodies, body); Mend(j, "BodyB", bodies, body); }
    }

    static Func<object, string, int, int> Numbers<T>(IList<T> list) where T : class
    {
        var at = new Dictionary<object, int>();
        for (int i = 0; i < list.Count; i++) if (!at.ContainsKey(list[i])) at.Add(list[i], i);
        return (item, name, none) =>
        {
            var fake = Fake.Of(item);
            object value = name == null ? item : fake.Get(name), was;
            int index;
            if (value != null) return at.TryGetValue(value, out index) ? index : none;
            return fake.Values.TryGetValue(name + WAS, out was) ? (int)was : none;
        };
    }

    public static IPEPmd ToPmd(IPEXPmd model)
    {
        // Списки плагина остаются как были.
        var pex = Copy(Fake.Of(model));
        Normalize(pex);
        var bone = Numbers(pex.Bone); var vertex = Numbers(pex.Vertex); var body = Numbers(pex.Body); var morph = Numbers(pex.Expression);
        var pmd = (IPEPmd)Fake.Data(typeof(IPEPmd));
        var to = Fake.Of(pmd);
        to.Origin = Fake.Of(pex).Origin;
        pmd.Header = (IPEHeader)pex.Header.Clone();
        foreach (var x in pex.Vertex)
        {
            var v = Twin<IPEVertex>(x);
            v.Bone1 = bone(x, "Bone1", 0); v.Bone2 = bone(x, "Bone2", 0);
            pmd.Vertex.Add(v);
        }
        foreach (var x in pex.Material)
        {
            var m = Twin<IPEMaterial>(x);
            m.FaceVertexCount = x.Faces.Count * 3;
            foreach (var f in x.Faces) foreach (var v in new[] { f.Vertex1, f.Vertex2, f.Vertex3 }) pmd.Face.Add(vertex(v, null, 0));
            pmd.Material.Add(m);
        }
        foreach (var x in pex.Bone)
        {
            var b = Twin<IPEBone>(x);
            b.Parent = bone(x, "Parent", -1); b.To = bone(x, "To", 0);
            b.IKParent = x.Kind == BoneKind.RotateRatio ? x.RotationRatio : bone(x, "IKParent", 0);
            pmd.Bone.Add(b);
        }
        foreach (var x in pex.IK)
        {
            var k = Twin<IPEIK>(x);
            k.IK = bone(x, "IK", 0); k.Target = bone(x, "Target", 0);
            Fake.Of(k).Values["Links"] = x.Links.Select(b => bone(b, null, 0)).ToList();
            pmd.IK.Add(k);
        }
        foreach (var x in pex.Expression)
        {
            var m = Twin<IPEExpression>(x);
            var offsets = new List<IPEExpressionOffset>();
            foreach (var o in x.Offsets) { var next = Twin<IPEExpressionOffset>(o); next.Index = vertex(o, "Vertex", 0); offsets.Add(next); }
            Fake.Of(m).Values["Offsets"] = offsets;
            pmd.Expression.Add(m);
        }
        foreach (int n in Numbered(pex, "FrameExpression", pex.FrameExpression, morph, bone)) pmd.FrameExpression.Add(n);
        foreach (var x in pex.FrameBone)
        {
            var f = Twin<IPEFrameBone>(x);
            Fake.Of(f).Values["Bones"] = Numbered(x, "Bones", x.Bones, bone, morph);
            pmd.FrameBone.Add(f);
        }
        foreach (var x in pex.Body) { var b = Twin<IPEBody>(x); b.Bone = bone(x, "Bone", -1); pmd.Body.Add(b); }
        foreach (var x in pex.Joint)
        {
            var j = Twin<IPEJoint>(x);
            j.BodyA = body(x, "BodyA", -1); j.BodyB = body(x, "BodyB", -1);
            pmd.Joint.Add(j);
        }
        to.Values["ToonName"] = pex.ToonName.Clone();
        object path;
        if (Fake.Of(model).Values.TryGetValue("FilePath", out path)) pmd.FilePath = (string)path;
        return pmd;
    }
}

/// Фигуры для такой модели: их строит тот же строитель, что и для PMX.
class Shapes : IPEXPrimitiveBuilder
{
    readonly IPEXPmd to;
    public Shapes(IPEXPmd to) { this.to = to; }

    void Add(int material, IPEVector3 pos, IPEXBone bone, Action<IPXPmx, V3> draw)
    {
        var faces = to.Material[material].Faces;
        var pmx = Figures.Pmx();
        pmx.Clear();
        pmx.Material.Add(PXCBridge.Builder.Material());
        draw(pmx, new V3(pos));
        var of = new Dictionary<IPXVertex, IPEXVertex>();
        foreach (var v in pmx.Vertex)
        {
            var x = (IPEXVertex)Fake.Data(typeof(IPEXVertex));
            x.Position = new V3(v.Position); x.Normal = new V3(v.Normal); x.TextureUV = new V2(v.UV);
            x.Bone1 = bone;
            x.Weight = 100;
            of.Add(v, x);
            to.Vertex.Add(x);
        }
        foreach (var f in pmx.Material[0].Faces) faces.Add(Linked.Face(of[f.Vertex1], of[f.Vertex2], of[f.Vertex3]));
    }

    static IPXCPrimitiveBuilder All { get { return PXCBridge.PrimitiveBuilder; } }
    public void AddPlane(int m, IPEVector3 pos, float w, float h, int uc, int vc, int dir, bool uv, IPEXBone bone) { Add(m, pos, bone, (pmx, at) => All.AddPlane(pmx, 0, at, w, h, uc, vc, dir, uv, null)); }
    public void AddBox(int m, IPEVector3 pos, float w, float h, float d, IPEXBone bone) { Add(m, pos, bone, (pmx, at) => All.AddBox(pmx, 0, at, w, h, d, null)); }
    public void AddSphere(int m, IPEVector3 pos, float r, int slices, int stacks, IPEXBone bone) { Add(m, pos, bone, (pmx, at) => All.AddSphere(pmx, 0, at, r, slices, stacks, null)); }
    public void AddCylinder(int m, IPEVector3 pos, float r1, float r2, float length, int slices, int stacks, IPEXBone bone) { Add(m, pos, bone, (pmx, at) => All.AddCylinder(pmx, 0, at, r1, r2, length, slices, stacks, null)); }
    public void AddTorus(int m, IPEVector3 pos, float r1, float r2, int sides, int rings, IPEXBone bone) { Add(m, pos, bone, (pmx, at) => All.AddTorus(pmx, 0, at, r1, r2, sides, rings, null)); }
    public void AddText(int m, IPEVector3 pos, Font font, string text, float d, float ex, IPEXBone bone) { Add(m, pos, bone, (pmx, at) => All.AddText(pmx, 0, at, font, text, d, ex, null)); }
}
