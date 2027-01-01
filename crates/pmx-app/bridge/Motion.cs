// Движения VMD для плагинов: ключи, имена, чтение и запись файла.
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using PEPlugin.Pmd;
using PEPlugin.Pmx;
using PEPlugin.SDX;
using PEPlugin.Vmd;
using SlimDX;

/// Кривая перехода между ключами: две точки на поле 0..127.
class Curve : IPEVmdIPL
{
    public int X1 { get; set; }
    public int Y1 { get; set; }
    public int X2 { get; set; }
    public int Y2 { get; set; }

    public Curve() { SetLinear(); }
    public Curve(int x1, int y1, int x2, int y2) { X1 = x1; Y1 = y1; X2 = x2; Y2 = y2; }
    public void SetLinear() { X1 = Y1 = 20; X2 = Y2 = 107; }
    public object Clone() { return new Curve(X1, Y1, X2, Y2); }

    public static IPEVmdIPL Copy(IPEVmdIPL c) { return (IPEVmdIPL)c.Clone(); }
    public static bool Same(IPEVmdIPL a, IPEVmdIPL b) { return a.X1 == b.X1 && a.Y1 == b.Y1 && a.X2 == b.X2 && a.Y2 == b.Y2; }
    public static byte Byte(int v) { return (byte)Math.Max(0, Math.Min(127, v)); }

    static double Bezier(double a, double b, double t) { return 3 * t * (1 - t) * (1 - t) * a + 3 * t * t * (1 - t) * b + t * t * t; }

    /// Доля пути в доле времени `part`.
    public static float At(IPEVmdIPL c, float part)
    {
        if (c.X1 == c.Y1 && c.X2 == c.Y2) return part;
        double low = 0, high = 1;
        for (int i = 0; i < 30; i++)
        {
            double t = (low + high) / 2;
            if (Bezier(c.X1 / 127.0, c.X2 / 127.0, t) < part) low = t; else high = t;
        }
        return (float)Bezier(c.Y1 / 127.0, c.Y2 / 127.0, (low + high) / 2);
    }
}

abstract class Key : IPEVmdFrameKey
{
    public int FrameIndex { get; set; }
    public int CompareTo(IPEVmdFrameKey other) { return FrameIndex.CompareTo(other.FrameIndex); }
    public abstract object Clone();

    protected static IPEVector3 Copy(IPEVector3 v) { return new V3(v); }
    public static bool Same(IPEVector3 a, IPEVector3 b) { return a.X == b.X && a.Y == b.Y && a.Z == b.Z; }
}

class BoneKey : Key, IPEVmdBoneKey
{
    public int BoneIndex { get; set; }
    public IPEVector3 Translation { get; set; }
    public IPEQuaternion Rotation { get; set; }
    public IPEVmdIPL IplX { get; set; }
    public IPEVmdIPL IplY { get; set; }
    public IPEVmdIPL IplZ { get; set; }
    public IPEVmdIPL IplR { get; set; }
    public bool PhysicsOff { get; set; }

    public BoneKey() : this(0, 0, new V3(), new Q()) { }
    public BoneKey(int frame, int bone, IPEVector3 move, IPEQuaternion turn)
    {
        FrameIndex = frame; BoneIndex = bone; Translation = move; Rotation = turn;
        IplX = new Curve(); IplY = new Curve(); IplZ = new Curve(); IplR = new Curve();
    }

    public IPEVmdIPL[] Curves { get { return new[] { IplX, IplY, IplZ, IplR }; } }
    public int CompareTo(IPEVmdBoneKey other) { return FrameIndex.CompareTo(other.FrameIndex); }
    public override object Clone()
    {
        return new BoneKey(FrameIndex, BoneIndex, Copy(Translation), new Q(Rotation))
        {
            IplX = Curve.Copy(IplX), IplY = Curve.Copy(IplY), IplZ = Curve.Copy(IplZ), IplR = Curve.Copy(IplR), PhysicsOff = PhysicsOff,
        };
    }

    public static bool Equal(IPEVmdBoneKey a, IPEVmdBoneKey b)
    {
        var p = a.Rotation; var q = b.Rotation;
        return Same(a.Translation, b.Translation) && p.X == q.X && p.Y == q.Y && p.Z == q.Z && p.W == q.W
            && Curve.Same(a.IplX, b.IplX) && Curve.Same(a.IplY, b.IplY) && Curve.Same(a.IplZ, b.IplZ) && Curve.Same(a.IplR, b.IplR);
    }
}

class MorphKey : Key, IPEVmdMorphKey
{
    public int MorphIndex { get; set; }
    public float Value { get; set; }
    public int CompareTo(IPEVmdMorphKey other) { return FrameIndex.CompareTo(other.FrameIndex); }
    public override object Clone() { return MemberwiseClone(); }
}

class CameraKey : Key, IPEVmdCameraKey
{
    public float Distance { get; set; }
    public IPEVector3 Position { get; set; }
    public IPEVector3 Angle { get; set; }
    public int FOV { get; set; }
    public bool IsPers { get; set; }
    public IPEVmdIPL IplX { get; set; }
    public IPEVmdIPL IplY { get; set; }
    public IPEVmdIPL IplZ { get; set; }
    public IPEVmdIPL IplR { get; set; }
    public IPEVmdIPL IplD { get; set; }
    public IPEVmdIPL IplFOV { get; set; }

    public CameraKey()
    {
        Position = new V3(); Angle = new V3();
        Curves = Enumerable.Range(0, 6).Select(i => (IPEVmdIPL)new Curve()).ToArray();
    }

    public IPEVmdIPL[] Curves
    {
        get { return new[] { IplX, IplY, IplZ, IplR, IplD, IplFOV }; }
        set { IplX = value[0]; IplY = value[1]; IplZ = value[2]; IplR = value[3]; IplD = value[4]; IplFOV = value[5]; }
    }

    public int CompareTo(IPEVmdCameraKey other) { return FrameIndex.CompareTo(other.FrameIndex); }
    public override object Clone()
    {
        var next = (CameraKey)MemberwiseClone();
        next.Position = Copy(Position); next.Angle = Copy(Angle);
        next.Curves = Curves.Select(Curve.Copy).ToArray();
        return next;
    }

    public static bool Equal(IPEVmdCameraKey a, IPEVmdCameraKey b)
    {
        return Same(a.Position, b.Position) && Same(a.Angle, b.Angle) && a.Distance == b.Distance && a.FOV == b.FOV && a.IsPers == b.IsPers
            && ((CameraKey)a).Curves.Zip(((CameraKey)b).Curves, Curve.Same).All(x => x);
    }
}

class LightKey : Key, IPEVmdLightKey
{
    public IPEVector3 Color { get; set; }
    public IPEVector3 Direction { get; set; }
    public LightKey() { Color = new V3(); Direction = new V3(); }
    public int CompareTo(IPEVmdLightKey other) { return FrameIndex.CompareTo(other.FrameIndex); }
    public override object Clone() { return new LightKey { FrameIndex = FrameIndex, Color = Copy(Color), Direction = Copy(Direction) }; }
}

class ShadowKey : Key, IPEVmdSelfShadowKey
{
    public int Mode { get; set; }
    public float Distance { get; set; }
    public int CompareTo(IPEVmdSelfShadowKey other) { return FrameIndex.CompareTo(other.FrameIndex); }
    public override object Clone() { return MemberwiseClone(); }
}

class ChainSwitch : IPEVmdIKEnable
{
    public int IKBoneIndex { get; set; }
    public bool Enable { get; set; }
    public ChainSwitch() { IKBoneIndex = -1; Enable = true; }
    public object Clone() { return MemberwiseClone(); }
}

class ShowKey : Key, IPEVmdVisibleIKKey
{
    public bool Visible { get; set; }
    public IPEVmdIKEnable[] IK { get; private set; }
    public ShowKey() { IK = new IPEVmdIKEnable[0]; }

    public void SetIK(int[] indices, bool[] enable)
    {
        IK = indices.Zip(enable, (i, on) => (IPEVmdIKEnable)new ChainSwitch { IKBoneIndex = i, Enable = on }).ToArray();
    }

    public int CompareTo(IPEVmdVisibleIKKey other) { return FrameIndex.CompareTo(other.FrameIndex); }
    public override object Clone()
    {
        return new ShowKey { FrameIndex = FrameIndex, Visible = Visible, IK = IK.Select(s => (IPEVmdIKEnable)s.Clone()).ToArray() };
    }
}

/// Имена костей или морфов и их номера.
class Names
{
    readonly Dictionary<string, int> index = new Dictionary<string, int>();
    readonly List<string> list = new List<string>();

    public void Set(IEnumerable<string> names)
    {
        index.Clear();
        list.Clear();
        foreach (string name in names) if (!string.IsNullOrEmpty(name)) Add(name);
    }

    /// Номер имени; незнакомое становится последним.
    public int Add(string name)
    {
        int i;
        if (index.TryGetValue(name, out i)) return i;
        index.Add(name, list.Count);
        list.Add(name);
        return list.Count - 1;
    }

    public int Find(string name) { int i; return name != null && index.TryGetValue(name, out i) ? i : -1; }
    public string At(int i) { return i >= 0 && i < list.Count ? list[i] : null; }
    public string[] All { get { return list.ToArray(); } }
}

class Motion : IPEVmd
{
    static readonly Encoding Ansi = Encoding.GetEncoding(932);
    const ushort PHYSICS_OFF = 3939;

    readonly Names bones = new Names(), morphs = new Names();
    public string ModelName { get; set; }
    public string FilePath { get; set; }
    public IList<IPEVmdBoneKey> Bone { get; private set; }
    public IList<IPEVmdMorphKey> Morph { get; private set; }
    public IList<IPEVmdCameraKey> Camera { get; private set; }
    public IList<IPEVmdLightKey> Light { get; private set; }
    public IList<IPEVmdSelfShadowKey> SelfShadow { get; private set; }
    public IList<IPEVmdVisibleIKKey> VisibleIK { get; private set; }

    public Motion()
    {
        ModelName = FilePath = "";
        Bone = new List<IPEVmdBoneKey>();
        Morph = new List<IPEVmdMorphKey>();
        Camera = new List<IPEVmdCameraKey>();
        Light = new List<IPEVmdLightKey>();
        SelfShadow = new List<IPEVmdSelfShadowKey>();
        VisibleIK = new List<IPEVmdVisibleIKKey>();
    }

    /// Все виды из построителя: без имён, с именами модели или списками имён и, может быть, сразу из файла.
    public static Motion Make(object[] a)
    {
        var vmd = new Motion();
        if (a.Length > 0 && a[0] is IPEPmd) vmd.SetNamesFromPmd((IPEPmd)a[0]);
        else if (a.Length > 0 && a[0] is IPXPmx) vmd.Init((IPXPmx)a[0]);
        else if (a.Length == 2)
        {
            if (a[0] != null) vmd.SetBoneNames((string[])a[0]);
            if (a[1] != null) vmd.SetMorphNames((string[])a[1]);
            return vmd;
        }
        if (a.Length == 2) vmd.FromFile((string)a[1]);
        return vmd;
    }

    public object Clone()
    {
        return new Motion
        {
            ModelName = ModelName, FilePath = FilePath, BoneNames = GetBoneNames(), MorphNames = GetMorphNames(),
            Bone = Copies(Bone), Morph = Copies(Morph), Camera = Copies(Camera), Light = Copies(Light),
            SelfShadow = Copies(SelfShadow), VisibleIK = Copies(VisibleIK),
        };
    }

    static List<T> Copies<T>(IEnumerable<T> list) where T : ICloneable { return list.Select(k => (T)k.Clone()).ToList(); }

    string[] BoneNames { set { bones.Set(value); } }
    string[] MorphNames { set { morphs.Set(value); } }
    public void SetBoneNames(string[] names) { bones.Set(names); }
    public string GetBoneName(int index) { return bones.At(index); }
    public string[] GetBoneNames() { return bones.All; }
    public int GetBoneIndex(string name) { return bones.Find(name); }
    public void SetMorphNames(string[] names) { morphs.Set(names); }
    public string GetMorphName(int index) { return morphs.At(index); }
    public string[] GetMorphNames() { return morphs.All; }
    public int GetMorphIndex(string name) { return morphs.Find(name); }

    public void SetNamesFromPmd(IPEPmd pmd)
    {
        ModelName = pmd.Header.ModelName;
        bones.Set(pmd.Bone.Select(b => b.Name));
        morphs.Set(pmd.Expression.Select(m => m.Name));
    }

    public void Init(IPEPmd pmd) { SetNamesFromPmd(pmd); ClearKeys(); }
    public void Init(IPXPmx pmx)
    {
        ModelName = pmx.ModelInfo.ModelName;
        bones.Set(pmx.Bone.Select(b => b.Name));
        morphs.Set(pmx.Morph.Select(m => m.Name));
        ClearKeys();
    }

    public void ClearKeys() { Bone.Clear(); Morph.Clear(); Camera.Clear(); Light.Clear(); SelfShadow.Clear(); VisibleIK.Clear(); }

    /// Из ключей одного кадра остаётся последний, остальные — по порядку кадров.
    static List<T> Ordered<T>(IEnumerable<T> keys, Func<T, int> whose) where T : IPEVmdFrameKey
    {
        return keys.Reverse().GroupBy(k => new { k.FrameIndex, whose = whose(k) }).Select(g => g.First()).Reverse().OrderBy(k => k.FrameIndex).ToList();
    }

    public void NormalizeKeys()
    {
        Bone = Ordered(Bone, k => k.BoneIndex);
        Morph = Ordered(Morph, k => k.MorphIndex);
        Camera = Ordered(Camera, k => 0);
        Light = Ordered(Light, k => 0);
        SelfShadow = Ordered(SelfShadow, k => 0);
        VisibleIK = Ordered(VisibleIK, k => 0);
    }

    public void TrimStartBlankKeys()
    {
        var all = new IEnumerable<IPEVmdFrameKey>[] { Bone, Morph, Camera, Light, SelfShadow, VisibleIK }.SelectMany(l => l).ToList();
        int first = all.Count == 0 ? 0 : all.Min(k => k.FrameIndex);
        if (first > 0) foreach (var key in all) key.FrameIndex -= first;
    }

    /// Убрать ключи, у которых оба соседа такие же.
    static List<T> Trimmed<T>(IList<T> keys, Func<T, int> whose, Func<T, T, bool> same) where T : class
    {
        var spare = new HashSet<T>();
        foreach (var group in keys.GroupBy(whose))
        {
            var line = group.ToList();
            for (int i = 1; i < line.Count - 1; i++) if (same(line[i - 1], line[i]) && same(line[i], line[i + 1])) spare.Add(line[i]);
        }
        return keys.Where(k => !spare.Contains(k)).ToList();
    }

    public void TrimKeys() { TrimBoneKeys(); TrimMorphKeys(); TrimCameraKeys(); TrimLightKeys(); }
    public void TrimBoneKeys() { Bone = Trimmed(Bone, k => k.BoneIndex, BoneKey.Equal); }
    public void TrimMorphKeys() { Morph = Trimmed(Morph, k => k.MorphIndex, (a, b) => a.Value == b.Value); }
    public void TrimCameraKeys() { Camera = Trimmed(Camera, k => 0, CameraKey.Equal); }
    public void TrimLightKeys() { Light = Trimmed(Light, k => 0, (a, b) => Key.Same(a.Color, b.Color) && Key.Same(a.Direction, b.Direction)); }

    /// Под этим именем MMD узнаёт движение камеры и света.
    public void SetModelNameForCameraLight() { ModelName = "カメラ・照明"; }

    static string Name(BinaryReader file, int size)
    {
        var bytes = file.ReadBytes(size);
        int end = Array.IndexOf(bytes, (byte)0);
        return Ansi.GetString(bytes, 0, end < 0 ? bytes.Length : end);
    }

    /// Имя занимает ровно `size` байт; за нулём — заполнитель.
    static void Name(BinaryWriter file, string name, int size, byte filler)
    {
        var place = Enumerable.Repeat(filler, size).ToArray();
        var bytes = Ansi.GetBytes(name ?? "");
        int length = Math.Min(bytes.Length, size);
        // Половину двухбайтового знака не оставляют.
        if (bytes.Length > size) { length = 0; foreach (char c in name) { int n = Ansi.GetByteCount(new[] { c }); if (length + n > size) break; length += n; } }
        Array.Copy(bytes, place, length);
        if (length < size) place[length] = 0;
        file.Write(place);
    }

    static V3 Three(BinaryReader file) { return new V3(file.ReadSingle(), file.ReadSingle(), file.ReadSingle()); }
    static void Three(BinaryWriter file, IPEVector3 v) { file.Write(v.X); file.Write(v.Y); file.Write(v.Z); }

    public void FromFile(string path)
    {
        using (var file = new BinaryReader(new MemoryStream(File.ReadAllBytes(path))))
        {
            string head = Name(file, 30);
            bool first = string.Equals(head, "Vocaloid Motion Data file", StringComparison.OrdinalIgnoreCase);
            if (!first && !string.Equals(head, "Vocaloid Motion Data 0002", StringComparison.OrdinalIgnoreCase)) throw new Exception("Файл не является VMD");
            ClearKeys();
            ModelName = Name(file, first ? 10 : 20);
            // Последних разделов в файле может не быть.
            Action<Action> each = read =>
            {
                if (file.BaseStream.Position >= file.BaseStream.Length) return;
                for (int left = file.ReadInt32(); left > 0; left--) read();
            };
            each(() => Bone.Add(ReadBone(file)));
            each(() => { int i = morphs.Add(Name(file, 15)); Morph.Add(new MorphKey { MorphIndex = i, FrameIndex = file.ReadInt32(), Value = file.ReadSingle() }); });
            each(() => Camera.Add(ReadCamera(file, first)));
            each(() => Light.Add(new LightKey { FrameIndex = file.ReadInt32(), Color = Three(file), Direction = Three(file) }));
            each(() => SelfShadow.Add(new ShadowKey { FrameIndex = file.ReadInt32(), Mode = file.ReadByte(), Distance = file.ReadSingle() }));
            each(() => VisibleIK.Add(ReadShow(file)));
        }
        FilePath = path;
    }

    BoneKey ReadBone(BinaryReader file)
    {
        int bone = bones.Add(Name(file, 15));
        var key = new BoneKey(file.ReadInt32(), bone, Three(file), new Q(file.ReadSingle(), file.ReadSingle(), file.ReadSingle(), file.ReadSingle()));
        var bytes = file.ReadBytes(64);
        // Кривые — в каждом четвёртом байте; на месте двух других бывает отметка о выключенной физике.
        Func<int, Curve> curve = n => new Curve(bytes[n * 16], bytes[n * 16 + 4], bytes[n * 16 + 8], bytes[n * 16 + 12]);
        key.IplX = curve(0); key.IplY = curve(1); key.IplZ = curve(2); key.IplR = curve(3);
        key.PhysicsOff = BitConverter.ToUInt16(bytes, 2) == PHYSICS_OFF;
        return key;
    }

    static CameraKey ReadCamera(BinaryReader file, bool first)
    {
        var key = new CameraKey { FrameIndex = file.ReadInt32(), Distance = file.ReadSingle(), Position = Three(file), Angle = Three(file), FOV = 45, IsPers = true };
        var bytes = file.ReadBytes(first ? 4 : 24);
        // У первого вида файла кривая одна на всё.
        key.Curves = Enumerable.Range(0, 6).Select(i => first ? 0 : i * 4)
            .Select(i => first ? new Curve(bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]) : new Curve(bytes[i], bytes[i + 2], bytes[i + 1], bytes[i + 3]))
            .ToArray<IPEVmdIPL>();
        if (!first) { key.FOV = file.ReadInt32(); key.IsPers = file.ReadByte() == 0; }
        return key;
    }

    ShowKey ReadShow(BinaryReader file)
    {
        var key = new ShowKey { FrameIndex = file.ReadInt32(), Visible = file.ReadByte() != 0 };
        int count = file.ReadInt32();
        var which = new List<int>();
        var on = new List<bool>();
        for (; count > 0; count--) { which.Add(bones.Find(Name(file, 20))); on.Add(file.ReadByte() != 0); }
        key.SetIK(which.ToArray(), on.ToArray());
        return key;
    }

    public void ToFile(string path, bool trimKeys = true)
    {
        if (trimKeys) TrimKeys();
        var memory = new MemoryStream();
        using (var file = new BinaryWriter(memory)) Write(file);
        File.WriteAllBytes(path, memory.ToArray());
        FilePath = path;
    }

    static void Each<T>(BinaryWriter file, IList<T> keys, Action<T> write) where T : IPEVmdFrameKey
    {
        file.Write(keys.Count);
        foreach (var key in keys.OrderBy(k => k.FrameIndex)) write(key);
    }

    void Write(BinaryWriter file)
    {
        Name(file, "Vocaloid Motion Data 0002", 30, 0);
        Name(file, ModelName, 20, 253);
        Each(file, Bone, k =>
        {
            Name(file, bones.At(k.BoneIndex), 15, 253);
            file.Write(k.FrameIndex);
            Three(file, k.Translation);
            foreach (float v in new[] { k.Rotation.X, k.Rotation.Y, k.Rotation.Z, k.Rotation.W }) file.Write(v);
            var bytes = new byte[64];
            int at = 0;
            foreach (var c in new[] { k.IplX, k.IplY, k.IplZ, k.IplR }) foreach (int v in new[] { c.X1, c.Y1, c.X2, c.Y2 }) { bytes[at] = Curve.Byte(v); at += 4; }
            if (k.PhysicsOff) BitConverter.GetBytes(PHYSICS_OFF).CopyTo(bytes, 2);
            file.Write(bytes);
        });
        Each(file, Morph, k => { Name(file, morphs.At(k.MorphIndex), 15, 253); file.Write(k.FrameIndex); file.Write(k.Value); });
        Each(file, Camera, k =>
        {
            file.Write(k.FrameIndex); file.Write(k.Distance);
            Three(file, k.Position); Three(file, k.Angle);
            foreach (var c in new[] { k.IplX, k.IplY, k.IplZ, k.IplR, k.IplD, k.IplFOV }) foreach (int v in new[] { c.X1, c.X2, c.Y1, c.Y2 }) file.Write(Curve.Byte(v));
            file.Write(k.FOV);
            file.Write((byte)(k.IsPers ? 0 : 1));
        });
        Each(file, Light, k => { file.Write(k.FrameIndex); Three(file, k.Color); Three(file, k.Direction); });
        Each(file, SelfShadow, k => { file.Write(k.FrameIndex); file.Write((byte)k.Mode); file.Write(k.Distance); });
        Each(file, VisibleIK, k =>
        {
            file.Write(k.FrameIndex); file.Write((byte)(k.Visible ? 1 : 0)); file.Write(k.IK.Length);
            foreach (var chain in k.IK) { Name(file, bones.At(chain.IKBoneIndex), 20, 253); file.Write((byte)(chain.Enable ? 1 : 0)); }
        });
    }
}

/// Ключи по кадрам без повторов: между двумя соседними значение ищет `between`.
class Line<K> where K : class, IPEVmdFrameKey
{
    readonly SortedList<int, K> keys = new SortedList<int, K>();

    public Line(IEnumerable<K> list) { foreach (var key in list) keys[key.FrameIndex] = key; }
    public bool Any { get { return keys.Count > 0; } }
    public int Last { get { return keys.Count == 0 ? -1 : keys.Keys[keys.Count - 1]; } }

    public T At<T>(int frame, Func<K, K, float, T> between)
    {
        int low = 0, high = keys.Count;
        while (low < high) { int middle = (low + high) / 2; if (keys.Keys[middle] < frame) low = middle + 1; else high = middle; }
        if (low == keys.Count) return between(keys.Values[low - 1], keys.Values[low - 1], 0f);
        var next = keys.Values[low];
        if (low == 0 || next.FrameIndex == frame) return between(next, next, 0f);
        var past = keys.Values[low - 1];
        return between(past, next, (float)(frame - past.FrameIndex) / (next.FrameIndex - past.FrameIndex));
    }
}

/// Поза одной кости по кадрам.
class PoseState : IPEVmdBonePoseState
{
    Line<IPEVmdBoneKey> line = new Line<IPEVmdBoneKey>(new IPEVmdBoneKey[0]);

    public static object Make(object[] a)
    {
        if (a.Length == 0) return new PoseState();
        var vmd = (IPEVmd)a[0];
        if (a[1] is int) { var one = new PoseState(); one.FromVmd(vmd, (int)a[1]); return one; }
        var list = ((int[])a[1]).Select(bone => { var one = new PoseState(); one.FromVmd(vmd, bone); return (IPEVmdBonePoseState)one; }).ToArray();
        return list.Length == 0 ? null : list;
    }

    public void FromVmd(IPEVmd vmd, int boneIndex) { line = new Line<IPEVmdBoneKey>(vmd.Bone.Where(k => k.BoneIndex == boneIndex)); }
    public void FromPoseArray(PEVmdBonePose[] arr) { line = new Line<IPEVmdBoneKey>(arr.Select((p, i) => new BoneKey(i, 0, new V3(p.T), new Q(p.R)))); }
    public void Clear() { FromPoseArray(new PEVmdBonePose[0]); }
    public PEVmdBonePose[] ToPoseArray() { return Enumerable.Range(0, line.Last + 1).Select(GetPose).ToArray(); }

    public IPEVmdBoneKey[] ToBoneKeyArray(int boneIndex, int startOffset = 0)
    {
        return ToPoseArray().Select((p, i) => (IPEVmdBoneKey)new BoneKey(startOffset + i, boneIndex, new V3(p.T), new Q(p.R))).ToArray();
    }

    /// Кривые здесь не в счёт: между ключами путь прямой.
    public PEVmdBonePose GetPose(int frame)
    {
        if (!line.Any) return new PEVmdBonePose();
        return line.At(frame, (a, b, part) => new PEVmdBonePose
        {
            T = Vector3.Lerp(new V3(a.Translation), new V3(b.Translation), part),
            R = Quaternion.Slerp(new Q(a.Rotation), new Q(b.Rotation), part),
        });
    }
}
