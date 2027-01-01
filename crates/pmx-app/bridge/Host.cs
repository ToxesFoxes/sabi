// Хозяин плагинов старого PMX Editor.
//
// Загружает .dll, написанные для открытого набора PEPlugin.dll, и отвечает им
// вместо старого редактора. С самим Sabi говорит строками через
// стандартный ввод и вывод: поля разделены табуляцией, модель передаётся
// временным файлом PMX. Внутренние библиотеки старого редактора не нужны.
//
// Собирается компилятором из состава Windows, поэтому язык — C# 5.
using System;
using System.Collections;
using System.Collections.Generic;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Runtime.Remoting.Messaging;
using System.Runtime.Remoting.Proxies;
using System.Text;
using System.Threading;
using System.Windows.Forms;
using PEPlugin;
using PEPlugin.Form;
using PEPlugin.Pmd;
using PEPlugin.Pmx;
using PEPlugin.SDX;
using PEPlugin.View;
using PXCPlugin;

/// Разговор с редактором.
static class Link
{
    static readonly object gate = new object();
    static readonly object turn = new object();
    static StreamWriter output;
    static readonly Queue<string[]> replies = new Queue<string[]>();
    static readonly HashSet<string> noted = new HashSet<string>();
    static bool closed;

    /// Редактора больше нет: кто ждёт ответа, получает ошибку, и следующие вопросы тоже.
    public static void Close()
    {
        lock (replies) { closed = true; Monitor.PulseAll(replies); }
    }

    public static void Open()
    {
        output = new StreamWriter(Console.OpenStandardOutput(), new UTF8Encoding(false));
        output.AutoFlush = true;
        // Плагин может печатать в консоль: это не должно попасть в разговор.
        Console.SetOut(TextWriter.Null);
    }

    static string Pack(string s)
    {
        return (s ?? "").Replace("\\", "\\\\").Replace("\t", "\\t").Replace("\r", "\\r").Replace("\n", "\\n");
    }

    static string Unpack(string s)
    {
        var b = new StringBuilder();
        for (int i = 0; i < s.Length; i++)
        {
            if (s[i] != '\\' || i + 1 == s.Length) { b.Append(s[i]); continue; }
            char c = s[++i];
            b.Append(c == 't' ? '\t' : c == 'n' ? '\n' : c == 'r' ? '\r' : c);
        }
        return b.ToString();
    }

    public static string[] Split(string line)
    {
        return line.Split('\t').Select(Unpack).ToArray();
    }

    public static void Send(params string[] fields)
    {
        try { lock (gate) output.WriteLine(string.Join("\t", fields.Select(Pack))); }
        catch (IOException) { Close(); }
    }

    public static void Reply(string[] fields)
    {
        lock (replies) { replies.Enqueue(fields); Monitor.PulseAll(replies); }
    }

    /// Записать файл, который заберёт редактор.
    public static string Save(string name, Action<string> write)
    {
        string path = Path.Combine(Path.GetTempPath(), "Sabi", name.Replace("*", System.Diagnostics.Process.GetCurrentProcess().Id.ToString()));
        Directory.CreateDirectory(Path.GetDirectoryName(path));
        write(path);
        return path;
    }

    /// Спросить редактор и дождаться ответа.
    public static string[] Ask(params string[] fields)
    {
        lock (turn)
        {
            Send(new[] { "ask" }.Concat(fields).ToArray());
            string[] reply;
            lock (replies)
            {
                while (replies.Count == 0 && !closed) Monitor.Wait(replies);
                if (replies.Count == 0) throw new InvalidOperationException("Sabi: закрыт");
                reply = replies.Dequeue();
            }
            if (reply.Length < 1 || reply[0] != "ok") throw new InvalidOperationException(reply.Length > 1 ? reply[1] : "Sabi: ?");
            return reply.Skip(1).ToArray();
        }
    }

    /// Один раз сказать человеку, что плагин попросил то, чего здесь нет.
    public static void Missing(string what)
    {
        lock (noted) if (!noted.Add(what)) return;
        Send("missing", what);
    }

    public static string Text(float v) { return v.ToString("R", CultureInfo.InvariantCulture); }
    public static float Number(string s) { return float.Parse(s, CultureInfo.InvariantCulture); }
    public static string Join(IEnumerable<int> list) { return string.Join(",", (list ?? new int[0]).Select(i => i.ToString(CultureInfo.InvariantCulture))); }
    public static int[] Indices(string s) { return s.Length == 0 ? new int[0] : s.Split(',').Select(int.Parse).ToArray(); }
    public static float[] Floats(string s) { return s.Length == 0 ? new float[0] : s.Split(',').Select(Number).ToArray(); }
}

/// Объект, который отвечает за любой интерфейс: свойства хранит у себя, на
/// остальное отвечает заданными действиями, а чего не умеет — о том сообщает.
class Fake : RealProxy
{
    public readonly Type Kind;
    public readonly Dictionary<string, object> Values = new Dictionary<string, object>();
    readonly Dictionary<string, Func<object[], object>> answers;
    readonly bool silent;
    /// Объект PMX, из которого получен этот объект прежнего вида.
    public object Origin;

    Fake(Type kind, Dictionary<string, Func<object[], object>> answers, bool silent) : base(kind)
    {
        Kind = kind;
        this.answers = answers;
        this.silent = silent;
    }

    public static T Make<T>(Dictionary<string, Func<object[], object>> answers) where T : class
    {
        return (T)new Fake(typeof(T), answers, false).GetTransparentProxy();
    }

    /// Новая часть модели с теми значениями, какие давал ей старый редактор. У видов со ссылками пустые ссылки пусты и так.
    public static object Fresh(Type kind)
    {
        object proxy = Data(kind);
        var v = Of(proxy).Values;
        bool numbers = !kind.Name.StartsWith("IPEX");
        switch (numbers ? kind.Name.Substring(3) : kind.Name.Substring(4))
        {
            case "Header": v["Version"] = 1f; v["EnglishName"] = true; break;
            case "Material": v["Diffuse"] = new V4(0, 0, 0, 1); v["Toon"] = -1; break;
            case "Bone": if (numbers) v["Parent"] = -1; break;
            case "IK": v["LimitOnce"] = 0.25f; if (numbers) v["IK"] = v["Target"] = -1; break;
            case "Expression": if (numbers) v["Enable"] = true; break;
            case "Body": v["Mass"] = 1f; v["PositionDamping"] = v["RotationDamping"] = v["Friction"] = 0.5f; break;
            case "Joint": if (numbers) v["BodyA"] = v["BodyB"] = -1; break;
        }
        return proxy;
    }

    /// Объект данных: только свойства и копирование.
    public static object Data(Type kind)
    {
        return new Fake(kind, new Dictionary<string, Func<object[], object>>(), true).GetTransparentProxy();
    }

    /// То же, но некоторые действия у него свои.
    public static Fake Item(Type kind, Dictionary<string, Func<object[], object>> answers) { return new Fake(kind, answers, true); }

    public static Fake Of(object proxy) { return proxy == null ? null : RemotingFake(proxy); }

    static Fake RemotingFake(object proxy)
    {
        return System.Runtime.Remoting.RemotingServices.IsTransparentProxy(proxy) ? System.Runtime.Remoting.RemotingServices.GetRealProxy(proxy) as Fake : null;
    }

    static object Default(Type t)
    {
        if (t == typeof(void)) return null;
        if (t == typeof(string)) return "";
        if (t == typeof(IPEVector2)) return new V2(0, 0);
        if (t == typeof(IPEVector3)) return new V3(0, 0, 0);
        if (t == typeof(IPEVector4)) return new V4(0, 0, 0, 0);
        if (t == typeof(M)) return new M();
        if (t == typeof(V3)) return new V3(0, 0, 0);
        if (t == typeof(bool[])) return new bool[16];
        if (t == typeof(string[])) return Enumerable.Repeat("", 10).ToArray();
        if (t.IsArray) return Array.CreateInstance(t.GetElementType(), 0);
        if (t.IsGenericType && t.GetGenericTypeDefinition() == typeof(IList<>)) return Activator.CreateInstance(typeof(List<>).MakeGenericType(t.GetGenericArguments()));
        if (t.IsValueType) return Activator.CreateInstance(t);
        return null;
    }

    public object Get(string name)
    {
        object v;
        if (Values.TryGetValue(name, out v)) return v;
        var p = Kind.GetProperty(name);
        v = p == null ? null : Default(p.PropertyType);
        Values[name] = v;
        return v;
    }

    /// На эти части другие только ссылаются: копия ссылается на те же.
    static readonly Type[] shared = { typeof(IPEXVertex), typeof(IPEXBone), typeof(IPEXBody) };

    public static object Copy(object v)
    {
        if (v is string || v == null) return v;
        var fake = Of(v);
        if (fake != null && shared.Contains(fake.Kind)) return v;
        var array = v as Array;
        if (array != null) return array.Clone();
        var list = v as IList;
        if (list != null)
        {
            var next = (IList)Activator.CreateInstance(v.GetType());
            foreach (var item in list) next.Add(Copy(item));
            return next;
        }
        var clone = v as ICloneable;
        return clone != null ? clone.Clone() : v;
    }

    public object CloneProxy()
    {
        var next = new Fake(Kind, answers, silent);
        next.Origin = Origin;
        foreach (var pair in Values) next.Values[pair.Key] = Copy(pair.Value);
        return next.GetTransparentProxy();
    }

    object Answer(MethodInfo method, object[] args)
    {
        string name = method.Name;
        Func<object[], object> answer;
        if (answers.TryGetValue(name, out answer)) return answer(args);
        if (method.DeclaringType == typeof(object))
        {
            if (name == "Equals") return ReferenceEquals(args[0], GetTransparentProxy());
            if (name == "GetHashCode") return System.Runtime.CompilerServices.RuntimeHelpers.GetHashCode(this);
            if (name == "GetType") return Kind;
            return Kind.Name;
        }
        if (name == "Clone" || (name == "ToPmd" && silent)) return CloneProxy();
        if (silent && Kind == typeof(IPEPmd) && Old.Does(this, name, args)) return null;
        if (name.StartsWith("set_")) { Values[name.Substring(4)] = args[0]; return null; }
        if (!silent) Link.Missing(Kind.Name + "." + name.Replace("get_", ""));
        if (name.StartsWith("get_") && args.Length == 0)
        {
            string property = name.Substring(4);
            // Часть редактора, которой здесь нет, отвечает такими же значениями по умолчанию.
            if (method.ReturnType.IsInterface && !method.ReturnType.IsGenericType && !Values.ContainsKey(property) && Default(method.ReturnType) == null && !silent)
                Values[property] = new Fake(method.ReturnType, new Dictionary<string, Func<object[], object>>(), false).GetTransparentProxy();
            if (!Values.ContainsKey(property)) Values[property] = Default(method.ReturnType);
            return Values[property];
        }
        if (silent) throw new NotSupportedException("Sabi: " + Kind.Name + "." + name);
        return Default(method.ReturnType);
    }

    public override IMessage Invoke(IMessage message)
    {
        var call = (IMethodCallMessage)message;
        try
        {
            object result = Answer((MethodInfo)call.MethodBase, call.InArgs);
            return new ReturnMessage(result, null, 0, call.LogicalCallContext, call);
        }
        catch (Exception e) { return new ReturnMessage(e, call); }
    }
}

/// Фигуры у самой модели. PEPlugin.dll отдаёт их только новым плагинам, а модель без них падает.
class Figures : IPXPrimitiveBuilder
{
    readonly IPXPmx pmx;
    Figures(IPXPmx pmx) { this.pmx = pmx; }

    /// Новая пустая модель, к которой можно добавлять фигуры.
    public static IPXPmx Pmx()
    {
        var pmx = PXCBridge.Builder.Pmx();
        var place = pmx.GetType().GetProperty("Primitive");
        if (place != null && place.CanWrite) place.SetValue(pmx, new Figures(pmx), null);
        return pmx;
    }

    static IPXCPrimitiveBuilder All { get { return PXCBridge.PrimitiveBuilder; } }
    public void AddPlane(int m, V3 pos, float w, float h, int uc, int vc, int dir, bool uv, IPXBone bone) { All.AddPlane(pmx, m, pos, w, h, uc, vc, dir, uv, bone); }
    public void AddBox(int m, V3 pos, float w, float h, float d, IPXBone bone) { All.AddBox(pmx, m, pos, w, h, d, bone); }
    public void AddSphere(int m, V3 pos, float r, int slices, int stacks, IPXBone bone) { All.AddSphere(pmx, m, pos, r, slices, stacks, bone); }
    public void AddCylinder(int m, V3 pos, float r1, float r2, float length, int slices, int stacks, IPXBone bone) { All.AddCylinder(pmx, m, pos, r1, r2, length, slices, stacks, bone); }
    public void AddTorus(int m, V3 pos, float r1, float r2, int sides, int rings, IPXBone bone) { All.AddTorus(pmx, m, pos, r1, r2, sides, rings, bone); }
    public void AddText(int m, V3 pos, Font font, string text, float d, float ex, IPXBone bone) { All.AddText(pmx, m, pos, font, text, d, ex, bone); }
}

/// Создатель частей PMX: всё делает настоящий, но модели от него — с фигурами.
class Maker : RealProxy
{
    Maker() : base(typeof(IPXPmxBuilder)) { }
    public static readonly IPXPmxBuilder Whole = (IPXPmxBuilder)new Maker().GetTransparentProxy();

    public override IMessage Invoke(IMessage message)
    {
        var call = (IMethodCallMessage)message;
        try
        {
            object result = call.MethodName == "Pmx" ? Figures.Pmx() : call.MethodBase.Invoke(PXCBridge.Builder, call.InArgs);
            return new ReturnMessage(result, null, 0, call.LogicalCallContext, call);
        }
        catch (Exception e) { return new ReturnMessage(e.InnerException ?? e, call); }
    }
}

/// Привязка вершины: четыре места «кость, вес» и всё, от чего зависит её вид.
class Skin
{
    readonly IPXBone[] bones;
    readonly float[] weights;
    readonly bool sdef, qdef;
    readonly V3 r0, r1;

    Skin(IPXBone[] bones, float[] weights, bool sdef, bool qdef, V3 r0, V3 r1)
    {
        this.bones = bones; this.weights = weights; this.sdef = sdef; this.qdef = qdef; this.r0 = r0; this.r1 = r1;
    }

    public Skin(IPXVertex v)
        : this(new[] { v.Bone1, v.Bone2, v.Bone3, v.Bone4 }, new[] { v.Weight1, v.Weight2, v.Weight3, v.Weight4 }, v.SDEF, v.QDEF, v.SDEF_R0, v.SDEF_R1) { }

    public void Put(IPXVertex v)
    {
        v.Bone1 = bones[0]; v.Bone2 = bones[1]; v.Bone3 = bones[2]; v.Bone4 = bones[3];
        v.Weight1 = weights[0]; v.Weight2 = weights[1]; v.Weight3 = weights[2]; v.Weight4 = weights[3];
        v.SDEF = sdef; v.QDEF = qdef; v.SDEF_R0 = r0; v.SDEF_R1 = r1;
    }

    /// Дойдёт ли привязка до файла такой, какая есть.
    public bool Fits(Dictionary<IPXBone, int> known)
    {
        for (int i = 0; i < 4; i++)
        {
            if (float.IsNaN(weights[i]) || float.IsInfinity(weights[i])) return false;
            if (weights[i] != 0f && (bones[i] == null || !known.ContainsKey(bones[i]))) return false;
        }
        if (weights[2] != 0f || weights[3] != 0f) return !sdef;
        if (weights[1] == 0f) return weights[0] == 1f;
        return qdef || Math.Abs(weights[0] + weights[1] - 1f) < 1e-5f;
    }

    /// Веса неизвестных костей — ноль, места — по убыванию веса (у SDEF — по номеру кости), вид — по числу
    /// ненулевых весов. К единице приводятся веса только одной и двух костей. Вес, который у бывшей SDEF остался
    /// на второй кости, не теряется.
    public Skin Normal(IList<IPXBone> all, Dictionary<IPXBone, int> known)
    {
        int at;
        Func<IPXBone, int> number = b => b != null && known.TryGetValue(b, out at) ? at : -1;
        var places = Enumerable.Range(0, 4).Select(i =>
        {
            bool sound = number(bones[i]) >= 0 && !float.IsNaN(weights[i]) && !float.IsInfinity(weights[i]);
            return new { Bone = number(bones[i]) < 0 ? null : bones[i], Weight = sound ? weights[i] : 0f };
        }).ToArray();
        int count = places.Count(p => p.Weight != 0f);
        bool soft = sdef && count != 1, turned = soft && number(places[0].Bone) > number(places[1].Bone);
        if (turned) places = new[] { places[1], places[0], places[2], places[3] };
        if (!soft) places = places.OrderByDescending(p => Math.Abs(p.Weight)).ToArray();
        bool four = !soft && (count > 2 || (qdef && count != 1));
        int used = soft ? 2 : four ? 4 : Math.Max(1, count);
        float sum = places.Take(used).Sum(p => p.Weight);
        var now = places.Select((p, i) => i < used ? four || sum == 0f ? p.Weight : p.Weight / sum : 0f).ToArray();
        // Без веса вершина стоит на первой кости целиком.
        if (!four && sum == 0f) now[0] = 1f;
        return new Skin(places.Select((p, i) => i < used ? p.Bone ?? all.FirstOrDefault() : null).ToArray(), now, soft, four && qdef, turned ? r1 : r0, turned ? r0 : r1);
    }
}

/// Нынешняя модель редактора.
static class Model
{
    static bool locked;

    public static IPXPmx Current()
    {
        var reply = Link.Ask("state");
        var pmx = Read(reply[0]);
        pmx.FilePath = reply[1];
        return pmx;
    }

    public static IPXPmx Read(string path)
    {
        var pmx = Figures.Pmx();
        using (var file = File.OpenRead(path)) pmx.FromStream(file);
        return pmx;
    }

    public static void Lock(bool on) { locked = on; }

    /// Записать модель плагина в файл. Библиотека пишет привязку не всякой вершины, поэтому привязки сначала
    /// приводятся к тому, что в файл ложится; сама модель плагина остаётся как была.
    public static void Write(IPXPmx pmx, string path)
    {
        float version = pmx.Header.Version;
        int sets = pmx.Header.UVACount;
        var bones = new Dictionary<IPXBone, int>();
        for (int i = 0; i < pmx.Bone.Count; i++) if (pmx.Bone[i] != null && !bones.ContainsKey(pmx.Bone[i])) bones.Add(pmx.Bone[i], i);
        var changed = new List<KeyValuePair<IPXVertex, Skin>>();
        foreach (var v in pmx.Vertex)
        {
            var was = new Skin(v);
            if (was.Fits(bones)) continue;
            changed.Add(new KeyValuePair<IPXVertex, Skin>(v, was));
            was.Normal(pmx.Bone, bones).Put(v);
        }
        try { using (var file = File.Create(path)) pmx.ToStream(file); }
        finally
        {
            foreach (var pair in changed) pair.Value.Put(pair.Key);
            pmx.Header.Version = version;
            pmx.Header.UVACount = sets;
        }
    }

    /// Записать в редактор `kind` из этой модели; без номеров — весь список.
    public static void Update(IPXPmx pmx, string kind = "all", int[] picked = null, bool quiet = false, bool old = false)
    {
        if (pmx == null) throw new ArgumentNullException("pmx");
        string path = Path.Combine(Path.GetTempPath(), "Sabi", "plugin-" + System.Diagnostics.Process.GetCurrentProcess().Id + ".pmx");
        Directory.CreateDirectory(Path.GetDirectoryName(path));
        // Запись пересчитывает и версию, и число наборов UV, а плагин мог назвать свои.
        string version = Link.Text(pmx.Header.Version), sets = pmx.Header.UVACount.ToString(CultureInfo.InvariantCulture);
        Write(pmx, path);
        bool whole = picked == null || (picked.Length == 1 && picked[0] < 0);
        Link.Ask("update", path, quiet || locked ? "1" : "0", kind, whole ? "*" : Link.Join(picked), old ? "old" : version, old ? "" : sets);
    }

    /// Что и с какими номерами назвал плагин в `Update(модель, вид, номер или номера)`.
    public static int[] Picked(object[] a) { return a.Length < 3 ? null : a[2] is int ? new[] { (int)a[2] } : (int[])a[2]; }

    static readonly Dictionary<PmxUpdateObject, string> parts = new Dictionary<PmxUpdateObject, string>
    {
        { PmxUpdateObject.None, "none" }, { PmxUpdateObject.Header, "header" }, { PmxUpdateObject.ModelInfo, "info" }, { PmxUpdateObject.Vertex, "vertices" },
        { PmxUpdateObject.Face, "faces" }, { PmxUpdateObject.Material, "materials" }, { PmxUpdateObject.Bone, "bones" }, { PmxUpdateObject.Morph, "morphs" },
        { PmxUpdateObject.Node, "frames" }, { PmxUpdateObject.Body, "bodies" }, { PmxUpdateObject.Joint, "joints" }, { PmxUpdateObject.SoftBody, "soft" },
    };

    public static object Update(object[] a)
    {
        string kind;
        if (a.Length < 2 || !parts.TryGetValue((PmxUpdateObject)a[1], out kind)) kind = "all";
        Update((IPXPmx)a[0], kind, Picked(a));
        return null;
    }

    static readonly Dictionary<UpdateObject, string> oldParts = new Dictionary<UpdateObject, string>
    {
        { UpdateObject.Header, "info" }, { UpdateObject.Vertex, "vertices" }, { UpdateObject.Face, "faces" }, { UpdateObject.Material, "materials" },
        { UpdateObject.ToonName, "materials" }, { UpdateObject.Bone, "chains" }, { UpdateObject.IK, "chains" }, { UpdateObject.Expression, "morphs" },
        { UpdateObject.FrameExpression, "frames" }, { UpdateObject.FrameBone, "frames" }, { UpdateObject.Body, "bodies" }, { UpdateObject.Joint, "joints" },
    };

    /// То же для прежнего вида модели.
    public static object UpdateOld(object[] a)
    {
        var what = a.Length < 2 ? UpdateObject.All : (UpdateObject)a[1];
        var picked = Picked(a);
        var pmx = Old.Into((IPEPmd)a[0]);
        string kind;
        // Остальных видов прежняя запись не знает и ничего не меняет.
        if (what == UpdateObject.All) kind = "all";
        else if (!oldParts.TryGetValue(what, out kind)) kind = "none";
        if (what == UpdateObject.ToonName) picked = null;
        Update(pmx, kind, picked, old: true);
        return null;
    }

    public static int[] Selected(string kind) { return Link.Indices(Link.Ask("selected", kind)[0]); }
    /// Выбранные грани старый редактор называл местами их вершин в общем списке: по три на грань.
    public static int[] Corners() { return Selected("faces").SelectMany(n => new[] { n * 3, n * 3 + 1, n * 3 + 2 }).ToArray(); }
    public static void SelectCorners(int[] list) { Select("faces", (list ?? new int[0]).Select(i => i / 3).Distinct().ToArray()); }
    public static void Select(string kind, int[] list) { Link.Ask("select", kind, Link.Join(list)); }
}

/// Модель в прежнем, упрощённом виде — таком, каким его знал формат PMD.
/// Обратно переносится только то, что плагин изменил: остальное в PMX цело.
static class Old
{
    static object Same(object v)
    {
        if (v is V3) return new V3(((V3)v).X, ((V3)v).Y, ((V3)v).Z);
        if (v is V4) return new V4(((V4)v).X, ((V4)v).Y, ((V4)v).Z, ((V4)v).W);
        if (v is V2) return new V2(((V2)v).X, ((V2)v).Y);
        return v;
    }

    static bool Equal(object a, object b)
    {
        if (a is IPEVector3 && b is IPEVector3)
        {
            var p = (IPEVector3)a; var q = (IPEVector3)b;
            return p.X == q.X && p.Y == q.Y && p.Z == q.Z;
        }
        if (a is IPEVector4 && b is IPEVector4)
        {
            var p = (IPEVector4)a; var q = (IPEVector4)b;
            return p.X == q.X && p.Y == q.Y && p.Z == q.Z && p.W == q.W;
        }
        if (a is IPEVector2 && b is IPEVector2)
        {
            var p = (IPEVector2)a; var q = (IPEVector2)b;
            return p.X == q.X && p.Y == q.Y;
        }
        var x = a as IEnumerable; var y = b as IEnumerable;
        if (x != null && y != null && !(a is string)) return x.Cast<object>().SequenceEqual(y.Cast<object>());
        return Equals(a, b);
    }

    static V3 Vector(object v) { var p = (IPEVector3)v; return new V3(p.X, p.Y, p.Z); }

    /// Номера объектов: ссылки PMX — на сами объекты, прежние — номерами.
    class Tables
    {
        public readonly Dictionary<object, int> Of = new Dictionary<object, int>();
        public Tables(IPXPmx pmx)
        {
            foreach (IEnumerable list in new IEnumerable[] { pmx.Vertex, pmx.Bone, pmx.Morph, pmx.Body })
            {
                int i = 0;
                foreach (object item in list) { if (!Of.ContainsKey(item)) Of.Add(item, i); i++; }
            }
        }
        public int At(object item, int none) { int i; return item != null && Of.TryGetValue(item, out i) ? i : none; }
    }

    static T New<T>(object origin, params object[] pairs) where T : class
    {
        object proxy = Fake.Data(typeof(T));
        var fake = Fake.Of(proxy);
        fake.Origin = origin;
        for (int i = 0; i < pairs.Length; i += 2) fake.Values[(string)pairs[i]] = pairs[i + 1];
        return (T)proxy;
    }

    static readonly string[] BODY = { "Name", "Mode", "Group", "BoxKind", "BoxSize", "Position", "Rotation", "Mass", "PositionDamping", "RotationDamping", "Restitution", "Friction" };
    static readonly string[] JOINT = { "Name", "Position", "Rotation", "Limit_MoveLow", "Limit_MoveHigh", "Limit_AngleLow", "Limit_AngleHigh", "SpringConst_Move", "SpringConst_Rotate" };

    static object[] Copied(object source, Type type, string[] names, params object[] more)
    {
        return names.SelectMany(n => new[] { (object)n, Same(type.GetProperty(n).GetValue(source, null)) }).Concat(more).ToArray();
    }

    static BoneKind Kind(IPXBone b, Dictionary<IPXBone, BoneKind> chained)
    {
        BoneKind place;
        if (b.IsIK) return BoneKind.IK;
        if (chained.TryGetValue(b, out place)) return place;
        if (b.IsAppendRotation) return b.Level == 0 || b.AppendRatio != 1f ? BoneKind.RotateRatio : BoneKind.RotateEffect;
        if (b.IsFixAxis) return BoneKind.Twist;
        if (!b.Visible) return BoneKind.Unvisible;
        return b.IsTranslation ? BoneKind.RotateMove : BoneKind.Rotate;
    }

    /// Кости прежнего вида. Цели и звенья цепочек помнят номер кости IK, а если цепочек несколько — последней.
    static List<IPEBone> Bones(IPXPmx pmx, Tables at)
    {
        var chained = new Dictionary<IPXBone, BoneKind>();
        var owner = new Dictionary<IPXBone, int>();
        for (int i = 0; i < pmx.Bone.Count; i++)
        {
            if (!pmx.Bone[i].IsIK) continue;
            var ik = pmx.Bone[i].IK;
            if (ik.Target != null) { chained[ik.Target] = BoneKind.IKTo; owner[ik.Target] = i; }
            foreach (var link in ik.Links.Where(l => l.Bone != null)) { chained[link.Bone] = BoneKind.IKLink; owner[link.Bone] = i; }
        }
        return pmx.Bone.Select(b =>
        {
            var kind = Kind(b, chained);
            int source = 0;
            if (kind == BoneKind.RotateEffect) source = at.At(b.AppendParent, 0);
            // У этого вида на месте номера — доля поворота в процентах.
            else if (kind == BoneKind.RotateRatio) source = (int)(b.AppendRatio * 100f);
            else owner.TryGetValue(b, out source);
            return New<IPEBone>(b, "Name", b.Name, "NameE", b.NameE, "Parent", at.At(b.Parent, -1), "To", at.At(b.ToBone, 0),
                "Kind", kind, "IKParent", source, "Position", Same(b.Position));
        }).ToList();
    }

    /// Строки рамки по порядку: свои — номерами, чужие (в рамке костей — морфы, в рамке выражений — кости) — как −(номер + 1).
    static List<int> Items(IPXNode node, Tables at, bool bones)
    {
        var list = new List<int>();
        foreach (var item in node.Items)
        {
            int n = item.IsBone ? at.At(item.BoneItem.Bone, -1) : at.At(item.MorphItem.Morph, -1);
            if (n >= 0) list.Add(item.IsBone == bones ? n : -n - 1);
        }
        return list;
    }

    static void PutItems(IPXPmx pmx, IPXNode node, IEnumerable<int> list, bool bones)
    {
        var build = PXCBridge.Builder;
        node.Items.Clear();
        foreach (int n in list)
        {
            int i = n >= 0 ? n : -n - 1;
            var bone = (n >= 0) == bones ? At(pmx.Bone, i) : null;
            var morph = (n >= 0) == bones ? null : At(pmx.Morph, i);
            if (bone != null) node.Items.Add(build.BoneNodeItem(bone));
            if (morph != null) node.Items.Add(build.MorphNodeItem(morph));
        }
    }

    static bool IsSystem(IPXPmx pmx, IPXNode node)
    {
        if (ReferenceEquals(node, pmx.RootNode) || ReferenceEquals(node, pmx.ExpressionNode)) return true;
        var mark = node.GetType().GetProperty("IsSystem");
        return mark != null && (bool)mark.GetValue(node, null);
    }

    /// Особая рамка модели. У копии модели `RootNode` и `ExpressionNode` — не те рамки, что стоят в списке.
    static IPXNode Special(IPXPmx pmx, string name, IPXNode own) { return pmx.Node.FirstOrDefault(n => n.Name == name && IsSystem(pmx, n)) ?? own; }

    static IPXNode Root(IPXPmx pmx) { return Special(pmx, "Root", pmx.RootNode); }
    static IPXNode Faces(IPXPmx pmx) { return Special(pmx, "表情", pmx.ExpressionNode); }

    /// Рамки без «Root» и «表情»: первой прежний вид не показывал, а вторая у него — отдельный список.
    static List<IPXNode> OwnFrames(IPXPmx pmx) { return pmx.Node.Where(n => !IsSystem(pmx, n)).ToList(); }

    static int Weight(IPXVertex v) { return v.Bone2 == null ? 100 : (int)Math.Round(Math.Max(0f, Math.Min(1f, v.Weight1)) * 100f); }

    static string[] UsualToons() { return Enumerable.Range(1, 10).Select(i => "toon" + i.ToString("00") + ".bmp").ToArray(); }

    /// Таблица из десяти теней и номера в ней: свои файлы занимают места обычных теней, которых нет ни у одного материала.
    /// Кому места не хватило, у того −1.
    static string[] Toons(IPXPmx pmx, out List<int> numbers)
    {
        var usual = UsualToons();
        var table = UsualToons();
        var names = pmx.Material.Select(m => m.Toon ?? "").ToList();
        var free = new Queue<int>(Enumerable.Range(0, usual.Length).Where(i => !names.Contains(usual[i])));
        foreach (string own in names.Where(n => n != "" && n != "toon0.bmp" && !usual.Contains(n)).Distinct().Take(free.Count).ToList()) table[free.Dequeue()] = own;
        numbers = names.Select(n => Array.IndexOf(table, n)).ToList();
        return table;
    }

    static string ToonOf(IPEPmd pmd, int number) { return number >= 0 && number < pmd.ToonName.Length ? pmd.ToonName[number] ?? "" : ""; }

    /// Действия самой модели прежнего вида; `false` — это не действие.
    public static bool Does(Fake fake, string name, object[] a)
    {
        var pmd = (IPEPmd)fake.GetTransparentProxy();
        switch (name)
        {
            case "Clear": Clear(fake, pmd); return true;
            // Эти три и в старом редакторе ничего не делали.
            case "InitializeNormalPmd": case "ToFileEx": case "ToStreamEx": return true;
            case "FromFile": Load(fake, (string)a[0], "pmd"); return true;
            case "FromFileEx": Load(fake, (string)a[0], "ex"); return true;
            case "FromStreamEx":
                Load(fake, Link.Save("stream-*.pmx", path => { using (var file = File.Create(path)) ((Stream)a[0]).CopyTo(file); }), "ex");
                return true;
            case "ToFile":
                Link.Ask("convert", Link.Save("write-*.pmx", path => Model.Write(Into(pmd), path)), "write", Path.GetFullPath((string)a[0]));
                pmd.FilePath = (string)a[0];
                return true;
        }
        return false;
    }

    static void Clear(Fake fake, IPEPmd pmd)
    {
        pmd.Header.Version = 1f;
        pmd.Header.ModelName = pmd.Header.ModelNameE = pmd.Header.Comment = pmd.Header.CommentE = "";
        foreach (var part in fake.Kind.GetProperties().Where(p => p.PropertyType.IsGenericType)) ((IList)fake.Get(part.Name)).Clear();
        UsualToons().CopyTo(pmd.ToonName, 0);
        pmd.FilePath = "";
    }

    /// Прочитать файл на место этой модели. О повреждённом PMD, как и старый редактор, спросить человека.
    static void Load(Fake fake, string path, string format)
    {
        var reply = Link.Ask("convert", Path.GetFullPath(path), format);
        IPXPmx pmx;
        if (reply[0] != "") pmx = Model.Read(reply[0]);
        else if (MessageBox.Show(reply[2], reply[3], MessageBoxButtons.YesNo, MessageBoxIcon.Question) == DialogResult.Yes) pmx = PXCBridge.Builder.Pmx();
        else throw new InvalidDataException(reply[1]);
        pmx.FilePath = "";
        var read = Fake.Of(From(pmx));
        fake.Origin = read.Origin;
        foreach (var pair in read.Values) fake.Values[pair.Key] = pair.Value;
    }

    public static IPEPmd From(IPXPmx pmx)
    {
        var at = new Tables(pmx);
        List<int> toon;
        var toons = Toons(pmx, out toon);
        var vertices = pmx.Vertex.Select(v => New<IPEVertex>(v, "Position", Same(v.Position), "Normal", Same(v.Normal), "TextureUV", Same(v.UV),
            "Bone1", at.At(v.Bone1, 0), "Bone2", at.At(v.Bone2, 0), "Weight", Weight(v), "NonEdgeFlag", v.EdgeScale == 0f)).ToList();
        var materials = pmx.Material.Select((m, i) => New<IPEMaterial>(m, "Name", m.Name, "Diffuse", Same(m.Diffuse), "Specular", Same(m.Specular), "Ambient", Same(m.Ambient),
            "Shininess", m.Power, "Toon", toon[i], "Edge", m.Edge, "FaceVertexCount", m.Faces.Count * 3, "TextureFileName", m.Tex, "SphereFileName", m.Sphere)).ToList();
        var faces = pmx.Material.SelectMany(m => m.Faces).SelectMany(f => new[] { at.At(f.Vertex1, 0), at.At(f.Vertex2, 0), at.At(f.Vertex3, 0) }).ToList();
        var bones = Bones(pmx, at);
        var chains = pmx.Bone.Where(b => b.IsIK).Select(b => New<IPEIK>(b, "IK", at.At(b, -1), "Target", at.At(b.IK.Target, -1), "LoopCount", b.IK.LoopCount,
            // В PMD предел поворота за шаг записан вчетверо меньшим числом.
            "LimitOnce", b.IK.Angle / 4f, "Links", b.IK.Links.Select(l => at.At(l.Bone, -1)).ToList())).ToList();
        // Морфы других видов стоят на своих местах, но смещений у них здесь не видно.
        var morphs = pmx.Morph.Select(m => New<IPEExpression>(m, "Name", m.Name, "NameE", m.NameE, "Category", (ExpressionCategory)m.Panel, "Enable", m.IsVertex,
            "Offsets", m.Offsets.OfType<IPXVertexMorphOffset>().Select(o => New<IPEExpressionOffset>(o, "Index", at.At(o.Vertex, -1), "Offset", Same(o.Offset))).ToList())).ToList();
        var frames = OwnFrames(pmx).Select(n => New<IPEFrameBone>(n, "Name", n.Name, "NameE", n.NameE, "Bones", Items(n, at, true))).ToList();
        var bodies = pmx.Body.Select(b => New<IPEBody>(b, Copied(b, typeof(IPXBody), BODY, "Bone", at.At(b.Bone, -1), "PassGroup", b.PassGroup.Clone()))).ToList();
        var joints = pmx.Joint.Select(j => New<IPEJoint>(j, Copied(j, typeof(IPXJoint), JOINT, "BodyA", at.At(j.BodyA, -1), "BodyB", at.At(j.BodyB, -1)))).ToList();
        var header = New<IPEHeader>(null, "Version", 1f, "ModelName", pmx.ModelInfo.ModelName, "ModelNameE", pmx.ModelInfo.ModelNameE,
            "Comment", pmx.ModelInfo.Comment, "CommentE", pmx.ModelInfo.CommentE, "EnglishName", true);
        return New<IPEPmd>(pmx, "Header", header, "Vertex", vertices, "Face", faces, "Material", materials, "Bone", bones, "IK", chains, "Expression", morphs,
            "FrameExpression", Items(Faces(pmx), at, false), "FrameBone", frames, "ToonName", toons, "Body", bodies, "Joint", joints, "FilePath", pmx.FilePath);
    }

    /// Собрать новый список PMX: прежние объекты берутся как были, для новых создаются пустые.
    static bool Rebuild<O, P>(IList<O> now, IList<P> list, Func<P> make) where P : class
    {
        var used = new HashSet<P>();
        var next = new List<P>();
        foreach (O item in now)
        {
            var origin = Fake.Of(item) == null ? null : Fake.Of(item).Origin as P;
            if (origin == null) origin = make();
            else if (used.Contains(origin)) origin = (P)((ICloneable)origin).Clone();
            used.Add(origin);
            next.Add(origin);
        }
        bool changed = !next.SequenceEqual(list);
        if (changed) { list.Clear(); foreach (P item in next) list.Add(item); }
        return changed;
    }

    static T At<T>(IList<T> list, object index) where T : class
    {
        int i = (int)index;
        return i >= 0 && i < list.Count ? list[i] : null;
    }

    /// Пройти по свойствам объекта и отдать те, что плагин изменил.
    static void Changed(object item, object before, Action<string, object> apply)
    {
        var fake = Fake.Of(item);
        var was = before == null ? null : Fake.Of(before);
        foreach (string name in fake.Kind.GetProperties().Where(p => p.CanWrite || p.PropertyType.IsArray || p.PropertyType.IsGenericType).Select(p => p.Name))
        {
            object value = fake.Get(name);
            if (was == null || !Equal(value, was.Get(name))) apply(name, value);
        }
    }

    /// Вид кости, хвост и то, за чем она поворачивается: смысл номеров зависит от вида.
    static void PutKind(IPEPmd pmd, IPEBone from, IPEBone past, IPXPmx pmx, IPXBone to)
    {
        bool kind = past == null || past.Kind != from.Kind, tail = past == null || past.To != from.To;
        bool source = past == null || past.IKParent != from.IKParent;
        if (kind) to.SetPMDBoneKind(from.Kind);
        if (from.Kind == BoneKind.RotateRatio)
        {
            if (kind || tail) to.AppendParent = At(pmx.Bone, from.To);
            if (kind || source) to.AppendRatio = from.IKParent * 0.01f;
            return;
        }
        // Нулевой номер значит «хвоста нет».
        if (tail) to.ToBone = from.To == 0 ? null : At(pmx.Bone, from.To);
        if (from.Kind == BoneKind.RotateEffect && (kind || source)) to.AppendParent = At(pmx.Bone, from.IKParent);
        if (from.Kind == BoneKind.RotateEffect && kind) to.AppendRatio = 1f;
        if (from.Kind == BoneKind.Twist && (kind || tail))
        {
            // Ось вращения идёт к хвосту, а без него — к первой кости.
            V3 a = Vector(from.Position), b = Vector((At(pmd.Bone, from.To) ?? pmd.Bone[0]).Position);
            float x = b.X - a.X, y = b.Y - a.Y, z = b.Z - a.Z, length = (float)Math.Sqrt(x * x + y * y + z * z);
            if (length > 0f) to.FixAxis = new V3(x / length, y / length, z / length);
        }
    }

    /// Перенести изменения из прежнего вида в модель.
    public static IPXPmx Into(IPEPmd pmd)
    {
        var build = PXCBridge.Builder;
        var pmx = Fake.Of(pmd) == null ? null : Fake.Of(pmd).Origin as IPXPmx;
        if (pmx == null) pmx = build.Pmx();
        // С чем сравнивать: каким этот же вид был до плагина.
        var was = From(pmx);
        var root = Items(Root(pmx), new Tables(pmx), true);
        Func<IEnumerable, Dictionary<object, object>> table = list =>
        {
            var d = new Dictionary<object, object>();
            foreach (object o in list) d[Fake.Of(o).Origin] = o;
            return d;
        };
        var before = new[] { (IEnumerable)was.Vertex, was.Material, was.Bone, was.Expression, was.FrameBone, was.Body, was.Joint }.Select(table).ToArray();
        Func<int, object, object> old = (kind, origin) => { object o; return before[kind].TryGetValue(origin, out o) ? o : null; };

        bool moved = Rebuild(pmd.Vertex, pmx.Vertex, build.Vertex);
        moved |= Rebuild(pmd.Material, pmx.Material, build.Material);
        // Если состав костей или тел изменился, прежние номера ссылок значат другое.
        bool bones = Rebuild(pmd.Bone, pmx.Bone, build.Bone), bodies = Rebuild(pmd.Body, pmx.Body, build.Body);
        Rebuild(pmd.Joint, pmx.Joint, build.Joint);
        bool morphs = Rebuild(pmd.Expression, pmx.Morph, () => { var m = build.Morph(); m.Kind = MorphKind.Vertex; return m; });
        var frames = OwnFrames(pmx);
        if (Rebuild(pmd.FrameBone, frames, build.Node))
        {
            foreach (var node in pmx.Node.Where(n => !IsSystem(pmx, n)).ToList()) pmx.Node.Remove(node);
            foreach (var node in frames) pmx.Node.Add(node);
        }

        Changed(pmd.Header, was.Header, (name, v) =>
        {
            if (name == "ModelName") pmx.ModelInfo.ModelName = (string)v;
            if (name == "ModelNameE") pmx.ModelInfo.ModelNameE = (string)v;
            if (name == "Comment") pmx.ModelInfo.Comment = (string)v;
            if (name == "CommentE") pmx.ModelInfo.CommentE = (string)v;
        });
        for (int i = 0; i < pmx.Vertex.Count; i++)
        {
            var from = pmd.Vertex[i]; var to = pmx.Vertex[i];
            bool skin = bones && (At(pmx.Bone, from.Bone1) != to.Bone1 || (to.Bone2 != null && At(pmx.Bone, from.Bone2) != to.Bone2));
            Changed(from, old(0, to), (name, v) =>
            {
                if (name == "Position") to.Position = Vector(v);
                if (name == "Normal") to.Normal = Vector(v);
                if (name == "TextureUV") to.UV = new V2(((IPEVector2)v).X, ((IPEVector2)v).Y);
                if (name == "NonEdgeFlag") to.EdgeScale = (bool)v ? 0f : 1f;
                if (name == "Bone1" || name == "Bone2" || name == "Weight") skin = true;
            });
            if (!skin) continue;
            to.QDEF = false; to.SDEF = false;
            to.Bone3 = null; to.Bone4 = null; to.Weight3 = 0f; to.Weight4 = 0f;
            to.Bone1 = At(pmx.Bone, from.Bone1);
            to.Weight1 = from.Weight / 100f;
            to.Bone2 = from.Weight >= 100 ? null : At(pmx.Bone, from.Bone2);
            to.Weight2 = 1f - to.Weight1;
        }
        for (int i = 0; i < pmx.Material.Count; i++)
        {
            var to = pmx.Material[i];
            Changed(pmd.Material[i], old(1, to), (name, v) =>
            {
                if (name == "Name") to.Name = (string)v;
                if (name == "Diffuse") { var c = (IPEVector4)v; to.Diffuse = new V4(c.X, c.Y, c.Z, c.W); }
                if (name == "Specular") to.Specular = Vector(v);
                if (name == "Ambient") to.Ambient = Vector(v);
                if (name == "Shininess") to.Power = (float)v;
                if (name == "Edge") to.Edge = (bool)v;
                if (name == "TextureFileName") to.Tex = (string)v;
                if (name == "SphereFileName") { to.Sphere = (string)v; to.SphereMode = to.Sphere.ToLowerInvariant().EndsWith(".spa") ? SphereType.Add : to.Sphere == "" ? SphereType.None : SphereType.Mul; }
            });
            // Имя даёт таблица: сменить его можно и в ней самой. Тень, которой в таблице не хватило места, остаётся.
            var past = old(1, to) as IPEMaterial;
            string toon = ToonOf(pmd, pmd.Material[i].Toon);
            if (past == null || ToonOf(was, past.Toon) != toon) to.Toon = toon;
        }
        if (moved || !pmd.Face.SequenceEqual(was.Face) || !pmd.Material.Select(m => m.FaceVertexCount).SequenceEqual(was.Material.Select(m => m.FaceVertexCount)))
        {
            int start = 0;
            for (int i = 0; i < pmx.Material.Count; i++)
            {
                pmx.Material[i].Faces.Clear();
                int end = Math.Min(pmd.Face.Count, start + pmd.Material[i].FaceVertexCount);
                for (; start + 2 < end; start += 3)
                {
                    var face = build.Face();
                    face.Vertex1 = At(pmx.Vertex, pmd.Face[start]);
                    face.Vertex2 = At(pmx.Vertex, pmd.Face[start + 1]);
                    face.Vertex3 = At(pmx.Vertex, pmd.Face[start + 2]);
                    if (face.Vertex1 != null && face.Vertex2 != null && face.Vertex3 != null) pmx.Material[i].Faces.Add(face);
                }
                start = end;
            }
        }
        for (int i = 0; i < pmx.Bone.Count; i++)
        {
            var from = pmd.Bone[i]; var to = pmx.Bone[i];
            Changed(from, old(2, to), (name, v) =>
            {
                if (name == "Name") to.Name = (string)v;
                if (name == "NameE") to.NameE = (string)v;
                if (name == "Position") to.Position = Vector(v);
                if (name == "Parent") to.Parent = At(pmx.Bone, v);
            });
            PutKind(pmd, from, old(2, to) as IPEBone, pmx, to);
            if (!bones) continue;
            to.Parent = At(pmx.Bone, from.Parent);
            if (to.ToBone != null && from.Kind != BoneKind.RotateRatio) to.ToBone = At(pmx.Bone, from.To);
            if (to.AppendParent == null) continue;
            if (from.Kind == BoneKind.RotateEffect) to.AppendParent = At(pmx.Bone, from.IKParent);
            else if (!pmx.Bone.Contains(to.AppendParent)) to.AppendParent = null;
        }
        foreach (var chain in pmd.IK)
        {
            var bone = At(pmx.Bone, chain.IK);
            if (bone == null) continue;
            var same = was.IK.FirstOrDefault(k => Fake.Of(k).Origin == bone);
            if (!bones && same != null && same.Target == chain.Target && same.LoopCount == chain.LoopCount && same.LimitOnce == chain.LimitOnce && same.Links.SequenceEqual(chain.Links)) continue;
            bone.IsIK = true;
            bone.IK.Target = At(pmx.Bone, chain.Target);
            bone.IK.LoopCount = chain.LoopCount;
            if (same == null || same.LimitOnce != chain.LimitOnce) bone.IK.Angle = chain.LimitOnce * 4f;
            var links = bone.IK.Links.ToList();
            bone.IK.Links.Clear();
            foreach (int index in chain.Links)
            {
                var target = At(pmx.Bone, index);
                if (target != null) bone.IK.Links.Add(links.FirstOrDefault(l => l.Bone == target) ?? build.IKLink(target));
            }
        }
        for (int i = 0; i < pmx.Morph.Count; i++)
        {
            var from = pmd.Expression[i]; var to = pmx.Morph[i];
            var past = old(3, to) as IPEExpression;
            if (past == null || past.Name != from.Name) to.Name = from.Name;
            if (past == null || past.NameE != from.NameE) to.NameE = from.NameE;
            if (past == null || past.Category != from.Category) to.Panel = (int)from.Category;
            // Смещений других видов прежний вид не показывает и не меняет.
            if (!to.IsVertex) continue;
            if (past != null && !moved && past.Offsets.Count == from.Offsets.Count && past.Offsets.Zip(from.Offsets, (a, b) => a.Index == b.Index && Equal(a.Offset, b.Offset)).All(x => x)) continue;
            to.Offsets.Clear();
            foreach (var o in from.Offsets)
            {
                var vertex = At(pmx.Vertex, o.Index);
                if (vertex != null) to.Offsets.Add(build.VertexMorphOffset(vertex, Vector(o.Offset)));
            }
        }
        for (int i = 0; i < frames.Count; i++)
        {
            var from = pmd.FrameBone[i]; var to = frames[i];
            var past = old(4, to) as IPEFrameBone;
            if (past == null || past.Name != from.Name) to.Name = from.Name;
            if (past == null || past.NameE != from.NameE) to.NameE = from.NameE;
            if (past == null || bones || morphs || !past.Bones.SequenceEqual(from.Bones)) PutItems(pmx, to, from.Bones, true);
        }
        if (bones || morphs) PutItems(pmx, Root(pmx), root, true);
        var faces = Faces(pmx);
        if (bones || morphs || !was.FrameExpression.SequenceEqual(pmd.FrameExpression)) PutItems(pmx, faces, pmd.FrameExpression, false);
        if (faces.Items.Count > 0 && !pmx.Node.Contains(faces))
        {
            faces.Name = "表情";
            faces.NameE = "Exp";
            pmx.Node.Insert(pmx.Node.Contains(Root(pmx)) ? 1 : 0, faces);
        }
        for (int i = 0; i < pmx.Body.Count; i++)
        {
            var from = pmd.Body[i]; var to = pmx.Body[i];
            Changed(from, old(5, to), (name, v) =>
            {
                if (name == "Bone") to.Bone = At(pmx.Bone, v);
                else if (name == "PassGroup") ((bool[])v).CopyTo(to.PassGroup, 0);
                else typeof(IPXBody).GetProperty(name).SetValue(to, v is IPEVector3 ? Vector(v) : v, null);
            });
            if (bones) to.Bone = At(pmx.Bone, from.Bone);
        }
        for (int i = 0; i < pmx.Joint.Count; i++)
        {
            var from = pmd.Joint[i]; var to = pmx.Joint[i];
            Changed(from, old(6, to), (name, v) =>
            {
                if (name == "BodyA") to.BodyA = At(pmx.Body, v);
                else if (name == "BodyB") to.BodyB = At(pmx.Body, v);
                else typeof(IPXJoint).GetProperty(name).SetValue(to, v is IPEVector3 ? Vector(v) : v, null);
            });
            if (!bodies) continue;
            to.BodyA = At(pmx.Body, from.BodyA);
            to.BodyB = At(pmx.Body, from.BodyB);
        }
        pmx.Normalize();
        return pmx;
    }
}

/// Плагин, найденный в папках.
class Found : IPERegisteredPluginInfo
{
    public string Name { get; set; }
    public string Version { get; set; }
    public string Description { get; set; }
    public IPEPluginOption Option { get; set; }
    public string AssemblyPath { get; set; }
    public string ClassName { get; set; }
    public string Kind;
    public string Menu;
    public string Ext = "";
    public object Module;
}

class RunArgs : IPERunArgs
{
    public bool IsBootup { get; set; }
    public string ModulePath { get; set; }
    public IPEPluginHost Host { get; set; }
}

class RunCArgs : IPXCPluginRunArgs
{
    public string ModulePath { get; set; }
    public IPXCPluginConnector Connector { get; set; }
}

/// Ответы новым плагинам (`IPXCPlugin`): всё идёт через один метод с номером вопроса.
class ViewLink : MarshalByRefObject, IPXCPluginConnector
{
    static byte[] Bytes(IEnumerable<float> list) { return list.SelectMany(BitConverter.GetBytes).ToArray(); }
    static float[] Three(object d) { var b = (byte[])d; return new[] { 0, 4, 8 }.Select(i => BitConverter.ToSingle(b, i)).ToArray(); }
    static float[] Camera(string what) { return Link.Floats(Link.Ask("camera", what)[0]); }

    static byte[] Figure(string kind, object d)
    {
        var numbers = ((object[])d).Select(v => Link.Text(Convert.ToSingle(v, CultureInfo.InvariantCulture)));
        return File.ReadAllBytes(Link.Ask("figure", kind, string.Join(",", numbers))[0]);
    }

    /// Объёмная надпись: файл с её моделью.
    public static string Letters(Font font, string text, float deviation, float depth)
    {
        return Link.Ask("text", font.Name, Link.Text(font.Size), font.Bold ? "1" : "0", font.Italic ? "1" : "0", Link.Text(deviation), Link.Text(depth), text)[0];
    }

    public object Connect(int n, object d)
    {
        switch (n)
        {
            case 963: return true;
            case 666:
                var command = d as string[];
                if (command != null && command.Length == 3 && command[0] == "UpdateModelSize")
                {
                    float factor;
                    if (float.TryParse(command[1], out factor)) Link.Ask("resize", Link.Text(factor), command[2]);
                }
                // Старый редактор показывал такое сообщение дважды: сначала без заголовка, потом с ним.
                if (command != null && command.Length > 1 && command[0] == "MsgOut")
                {
                    MessageBox.Show(command[1]);
                    if (command.Length > 2) MessageBox.Show(command[1], command[2], MessageBoxButtons.OK);
                }
                // Незнакомую просьбу, как и «ErrMsg», он молча пропускал.
                return null;
            case 1024:
                var state = Link.Ask("state");
                return new object[] { File.ReadAllBytes(state[0]), state[1] };
            case 1025:
                var parts = (object[])d;
                var pmx = PXCBridge.Builder.Pmx();
                using (var s = new MemoryStream((byte[])parts[0])) pmx.FromStream(s);
                Model.Update(pmx, quiet: parts.Length > 2 && (bool)parts[2]);
                return null;
            case 1026: return Bytes(Camera("axes"));
            case 1027: Link.Ask("redraw"); return null;
            case 1028:
            case 1031: var size = Camera("size"); return new Size((int)size[0], (int)size[1]);
            case 1029: return Bytes(Camera("view"));
            case 1030: return Bytes(Camera("projection"));
            case 1032: return Bytes(Camera("pivot"));
            case 1034: return Bytes(Camera("target"));
            case 1035: return Bytes(Camera("position"));
            case 1036: return Bytes(Camera("up"));
            case 1033: Link.Ask("pivot", string.Join(",", Three(d).Select(Link.Text))); return null;
            case 1037:
                Link.Ask("look", string.Join(",", ((object[])d).SelectMany(Three).Select(Link.Text)));
                return null;
            case 1038: return Bytes(Camera("cursor"));
            case 1039: Link.Ask("cursor", string.Join(",", Three(d).Select(Link.Text))); return null;
            case 1040: return Program.Sight("view", "bodies", null);
            case 1041: Program.Sight("view", "bodies", (bool[])d); return null;
            case 1042: return Program.Sight("view", "joints", null);
            case 1043: Program.Sight("view", "joints", (bool[])d); return null;
            case 1044: var corner = Camera("screen"); return new Point((int)corner[0], (int)corner[1]);
            case 1100: return Program.Of("plugin").Count;
            case 1103: return Program.Of("cplugin").Count;
            case 1101: return Program.Find("plugin", (string)((object[])d)[0], (bool)((object[])d)[1]);
            case 1104: return Program.Find("cplugin", (string)((object[])d)[0], (bool)((object[])d)[1]);
            case 1106: return Program.About(Program.Of("plugin").ElementAtOrDefault((int)d));
            case 1107: return Program.About(Program.Of("cplugin").ElementAtOrDefault((int)d));
            case 1108: return Program.About(Program.Of("cplugin").FirstOrDefault(p => ReferenceEquals(p.Module, d)));
            case 1102: Program.Run(Program.Of("plugin")[(int)d]); return null;
            case 1105: Program.Run(Program.Of("cplugin")[(int)d]); return null;
            case 1200: return Figure("box", d);
            case 1201: return Figure("sphere", d);
            case 1202: return Figure("cylinder", d);
            case 1203: return Figure("torus", d);
            case 1204:
                var t = (object[])d;
                return File.ReadAllBytes(Letters((Font)t[0], (string)t[1], (float)t[2], (float)t[3]));
        }
        if (n >= 1250 && n <= 1305) return Guests.Connect(n, d);
        Link.Missing("Connect(" + n + ")");
        return null;
    }

    public int[] GetSelectedVertexIndices() { return Model.Selected("vertices"); }
    public void SetSelectedVertexIndices(int[] list) { Model.Select("vertices", list); }
    public int[] GetSelectedFaceIndices() { return Model.Corners(); }
    public void SetSelectedFaceIndices(int[] list) { Model.SelectCorners(list); }
    public int[] GetSelectedBoneIndices() { return Model.Selected("bones"); }
    public void SetSelectedBoneIndices(int[] list) { Model.Select("bones", list); }
    public int[] GetSelectedBodyIndices() { return Model.Selected("bodies"); }
    public void SetSelectedBodyIndices(int[] list) { Model.Select("bodies", list); }
    public int[] GetSelectedJointIndices() { return Model.Selected("joints"); }
    public void SetSelectedJointIndices(int[] list) { Model.Select("joints", list); }
    public int[] GetVisibleMaterialIndices() { return Model.Selected("shown"); }
}

/// Модели, которые плагины ставят в 3D-вид, и события мыши для них.
/// Сами модели держит и рисует редактор.
static class Guests
{
    static readonly List<IPXConnector> listeners = new List<IPXConnector>();
    /// Плагины и модели, которые уходят вместе с ними.
    static readonly List<KeyValuePair<object, object>> owned = new List<KeyValuePair<object, object>>();
    static readonly Dictionary<string, Size> pictures = new Dictionary<string, Size>();
    static readonly string[] flags = { "visible", "light", "depth", "top" };
    static int files;
    static bool busy;

    static string[] Ask(params string[] words) { return Link.Ask(new[] { "guest" }.Concat(words).ToArray()); }
    static string Id(object v) { return Convert.ToString(v, CultureInfo.InvariantCulture); }
    static string Bit(object v) { return (bool)v ? "1" : "0"; }
    /// Числа C# лежат в байтах подряд, по четыре на число.
    static string Floats(object v)
    {
        var b = (byte[])v;
        return string.Join(",", Enumerable.Range(0, b.Length / 4).Select(i => Link.Text(BitConverter.ToSingle(b, i * 4))));
    }
    static byte[] Bytes(string s) { return s.Length == 0 ? null : Link.Floats(s).SelectMany(BitConverter.GetBytes).ToArray(); }
    static string Save(byte[] bytes)
    {
        string path = Path.Combine(Path.GetTempPath(), "Sabi", "guest-" + System.Diagnostics.Process.GetCurrentProcess().Id + "-" + files++ + ".bin");
        Directory.CreateDirectory(Path.GetDirectoryName(path));
        File.WriteAllBytes(path, bytes);
        return path;
    }

    static object Flag(int which, object id, string value)
    {
        string now = Ask("flag", Id(id), flags[which], value)[0];
        return now.Length == 0 ? which == 2 : now == "1";
    }

    public static object Connect(int n, object d)
    {
        var a = d as object[];
        switch (n)
        {
            case 1250:
                return uint.Parse(Ask("add", Save((byte[])a[0]), (string)a[1] ?? "", (string)a[2] ?? "", Floats(a[3]), Bit(a[4]), Bit(a[5]))[0]);
            case 1251:
                Ask("drop", Id(d));
                foreach (var l in listeners.ToArray()) l.Connect(5001, d);
                foreach (var key in pictures.Keys.Where(k => k.StartsWith(Id(d) + ":")).ToArray()) pictures.Remove(key);
                return d;
            case 1252: Flag(0, a[0], Bit(a[1])); return null;
            case 1253: return Flag(0, d, "");
            case 1254: Ask("world", Id(a[0]), Floats(a[1])); return null;
            case 1255: return Bytes(Ask("world", Id(d), "")[0]);
            case 1256: Ask("bone", Id(a[0]), Id(a[1]), Floats(a[2]), Floats(a[3]), Floats(a[4])); return null;
            case 1257: return Ask("name", Id(d))[0];
            case 1258: Ask("rest", Id(d), "bones"); return null;
            case 1259: Ask("morph", Id(a[0]), Id(a[1]), Link.Text((float)a[2])); return null;
            case 1260: Ask("rest", Id(d), "morphs"); return null;
            case 1261: Ask("pose", Id(d)); return null;
            case 1262:
                string made = Ask("keys", Id(a[0]), Link.Join((int[])a[1]))[0];
                return made.Length == 0 ? 0u : uint.Parse(made);
            case 1263: return Ask("unkey", Id(a[0]), Id(a[1]))[0] == "1";
            case 1264: Flag(1, a[0], Bit(a[1])); return null;
            case 1265: return Flag(1, d, "");
            case 1266: return Bytes(Ask("point", Id(a[0]), Id(a[1]))[0]);
            case 1267: return Bytes(Ask("normal", Id(a[0]), Id(a[1]))[0]);
            case 1268: return Bytes(Ask("joint", Id(a[0]), Id(a[1]))[0]);
            case 1269: return Bytes(Ask("matrix", Id(a[0]), Id(a[1]))[0]);
            case 1270: Ask("billboard", Id(a[0]), Id(a[1])); return null;
            case 1271: Flag(2, a[0], Bit(a[1])); return null;
            case 1272: return Flag(2, d, "");
            case 1273: Flag(3, a[0], Bit(a[1])); return null;
            case 1274: return Flag(3, d, "");
            case 1275: Ask("color", Id(a[0]), Id(a[1]), Id(a[2]), Floats(a[3])); return null;
            case 1276: Ask("edge", Id(a[0]), Id(a[1]), Bit(a[2]), Link.Text((float)a[3])); return null;
            case 1277:
                var size = new Size((int)a[2], (int)a[3]);
                pictures[Id(a[0]) + ":" + Id(a[1])] = size;
                Ask("picture", Id(a[0]), Id(a[1]), Id(size.Width), Id(size.Height), "");
                return null;
            case 1278:
                Size known;
                var pixels = (byte[])a[2];
                if (!pictures.TryGetValue(Id(a[0]) + ":" + Id(a[1]), out known) || pixels.Length != known.Width * known.Height * 4) return null;
                Ask("picture", Id(a[0]), Id(a[1]), Id(known.Width), Id(known.Height), Save(pixels));
                return null;
            case 1279: return Link.Indices(Ask("find", (string)a[0] ?? "", Bit(a[1]))[0]).Select(i => (uint)i).ToArray();
            case 1280: owned.Add(new KeyValuePair<object, object>(a[1], a[0])); return null;
            case 1281:
                if (Convert.ToInt32(a[2]) == 0) Ask("sides", Id(a[0]), Id(a[1]), Bit(a[3]));
                return null;
            case 1282: Ask("bone", Id(a[0]), Id(a[1]), Floats(a[2]), "", ""); return null;
            case 1283: Ask("bone", Id(a[0]), Id(a[1]), "", Floats(a[2]), ""); return null;
            case 1284: Ask("bone", Id(a[0]), Id(a[1]), "", "", Floats(a[2])); return null;
            case 1301: if (!listeners.Contains((IPXConnector)d)) listeners.Add((IPXConnector)d); return null;
            case 1302: listeners.Remove((IPXConnector)d); Heard(); return null;
            case 1303: case 1304: Heard(); return null;
            // Какие именно события слушают, неважно: лишние слушатель пропустит сам.
            case 1305: return null;
        }
        Link.Missing("Connect(" + n + ")");
        return null;
    }

    /// Плагин отпустили: модели, которые он просил убрать вместе с собой, уходят из вида.
    public static void Release(object plugin)
    {
        foreach (var pair in owned.Where(p => ReferenceEquals(p.Key, plugin)).ToArray())
        {
            owned.Remove(pair);
            Connect(1251, pair.Value);
        }
    }

    static void Heard()
    {
        Ask("listen", "views", Id(listeners.Sum(l => (int)l.Connect(5010, null))));
        var models = listeners.SelectMany(l => (uint[])((object[])l.Connect(5011, null))[1]).Distinct();
        Ask("listen", "models", string.Join(",", models.Select(m => Id(m))));
    }

    /// Событие от редактора: раздать плагинам и сказать, что они закончили.
    public static void Event(string[] w)
    {
        // Плагин ещё занят прошлым событием: у него открыто своё окно.
        bool open = busy;
        try
        {
            if (open || Application.OpenForms.Cast<Form>().Any(f => f.Modal)) return;
            busy = true;
            int kind = int.Parse(w[1]);
            object payload;
            if (w.Length < 5) payload = kind == 21 ? (object)byte.Parse(w[2]) : kind < 20 ? (object)int.Parse(w[2]) : null;
            else
            {
                Keyboard.Hold(int.Parse(w[2]));
                var mouse = Link.Indices(w[5]).Cast<object>().Concat(new object[] { Bytes(w[6]) });
                if (kind >= 1000) mouse = new object[] { uint.Parse(w[3]), uint.Parse(w[4]) }.Concat(mouse);
                if (w[7].Length > 0) mouse = mouse.Concat(Link.Indices(w[7]).Cast<object>()).Concat(new object[] { Bytes(w[8]) });
                payload = mouse.ToArray();
            }
            foreach (var l in listeners.ToArray()) l.Connect(kind, payload);
        }
        catch (Exception e) { Link.Send("error", "", e.Message); }
        finally
        {
            if (!open) busy = false;
            Link.Send("handled");
        }
    }
}

/// Клавиши Shift, Ctrl и Alt, зажатые в окне редактора: сам хозяин их не видит.
static class Keyboard
{
    [DllImport("user32.dll")] static extern bool GetKeyboardState(byte[] keys);
    [DllImport("user32.dll")] static extern bool SetKeyboardState(byte[] keys);
    [DllImport("user32.dll")] static extern bool EnumThreadWindows(int thread, Each each, IntPtr data);
    [DllImport("kernel32.dll")] static extern int GetCurrentThreadId();
    delegate bool Each(IntPtr window, IntPtr data);

    public static void Hold(int held)
    {
        var keys = new byte[256];
        if (!GetKeyboardState(keys)) return;
        for (int i = 0; i < 3; i++) keys[16 + i] = (byte)((held >> i & 1) != 0 ? 0x80 : 0);
        SetKeyboardState(keys);
    }

    /// Закрыть открытые меню: в редакторе щёлкнули мимо них.
    public static void CloseMenus()
    {
        var open = new List<ToolStripDropDown>();
        EnumThreadWindows(GetCurrentThreadId(), (window, data) =>
        {
            var menu = Control.FromHandle(window) as ToolStripDropDown;
            if (menu != null && menu.Visible) open.Add(menu);
            return true;
        }, IntPtr.Zero);
        foreach (var menu in open) menu.Close(ToolStripDropDownCloseReason.AppClicked);
    }
}

/// Окно плагина, которое ждёт ответа: пока оно открыто, редактор не отзывается, а само оно стоит поверх него.
static class Patience
{
    [DllImport("user32.dll")] static extern bool EnumThreadWindows(int thread, Each each, IntPtr data);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr window, int which);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr window, StringBuilder name, int size);
    [DllImport("user32.dll", EntryPoint = "SetWindowLongPtrW")] static extern IntPtr SetLong64(IntPtr window, int what, IntPtr value);
    [DllImport("user32.dll", EntryPoint = "SetWindowLongW")] static extern IntPtr SetLong32(IntPtr window, int what, IntPtr value);
    [DllImport("kernel32.dll")] static extern int GetCurrentThreadId();
    delegate bool Each(IntPtr window, IntPtr data);
    const int OWNER = 4, SET_OWNER = -8;
    static IntPtr editor;

    public static void Watch(SynchronizationContext ui)
    {
        Application.EnterThreadModal += (s, e) =>
        {
            if (!Tell("1")) return;
            Adopt();
            // Само окно появляется уже после этого события.
            ui.Post(_ => Adopt(), null);
        };
        Application.LeaveThreadModal += (s, e) => { Tell("0"); };
    }

    static bool Tell(string on)
    {
        try { editor = new IntPtr(long.Parse(Link.Ask("modal", on)[0], CultureInfo.InvariantCulture)); }
        catch (Exception) { editor = IntPtr.Zero; }
        return editor != IntPtr.Zero;
    }

    /// Отдать редактору окна, у которых ещё нет хозяина.
    static void Adopt()
    {
        if (editor == IntPtr.Zero) return;
        EnumThreadWindows(GetCurrentThreadId(), (window, data) =>
        {
            if (!IsWindowVisible(window) || GetWindow(window, OWNER) != IntPtr.Zero) return true;
            var form = Control.FromHandle(window) as Form;
            var name = new StringBuilder(64);
            GetClassName(window, name, name.Capacity);
            if (form != null ? !form.Modal : name.ToString() != "#32770") return true;
            if (IntPtr.Size == 8) SetLong64(window, SET_OWNER, editor); else SetLong32(window, SET_OWNER, editor);
            return true;
        }, IntPtr.Zero);
    }
}

/// Запуск. Здесь нет ни одного упоминания PEPlugin: библиотека ещё не найдена.
static class Entry
{
    public static string root;
    public static readonly List<string> folders = new List<string>();

    static Assembly Resolve(object sender, ResolveEventArgs e)
    {
        string name = new AssemblyName(e.Name).Name + ".dll";
        var places = new List<string> { @"Lib\PEPlugin", @"Lib\SlimDX\" + (IntPtr.Size == 8 ? "x64" : "x86") }.Select(p => Path.Combine(root, p));
        foreach (string place in places.Concat(folders))
        {
            string path = Path.Combine(place, name);
            if (File.Exists(path)) return Assembly.LoadFrom(path);
        }
        return null;
    }

    [STAThread]
    static int Main(string[] args)
    {
        root = args[0];
        Link.Open();
        AppDomain.CurrentDomain.AssemblyResolve += Resolve;
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        // Ошибка плагина не должна закрывать остальные: о ней говорит редактор.
        Application.SetUnhandledExceptionMode(UnhandledExceptionMode.CatchException);
        Application.ThreadException += (s, e) => Link.Send("error", "", e.Exception.Message);
        try { Program.Start(args.Skip(1).ToArray()); }
        catch (Exception e)
        {
            if (Blocked(e)) Link.Send("blocked", "");
            else Link.Send("fatal", (e.InnerException ?? e).Message);
            return 1;
        }
        return 0;
    }

    /// Windows не дала загрузить файл, потому что он помечен как скачанный.
    public static bool Blocked(Exception e)
    {
        for (; e != null; e = e.InnerException) if (e.HResult == unchecked((int)0x80131515)) return true;
        return false;
    }
}

static class Program
{
    static readonly List<Found> plugins = new List<Found>();
    static readonly Dictionary<string, object> shared = new Dictionary<string, object>();
    static IPEPluginHost host;
    static readonly ViewLink view = new ViewLink();

    public static List<Found> Of(string kind) { return plugins.Where(p => p.Kind == kind).ToList(); }

    /// Номера плагинов с такой подписью для меню, даже если в меню их нет; `part` — хватит и части подписи.
    public static int[] Find(string kind, string text, bool part)
    {
        var found = Of(kind).Select((p, i) => new { menu = Caption(p), i });
        return found.Where(x => part ? x.menu.Contains(text ?? "") : x.menu == text).Select(x => x.i).ToArray();
    }

    /// То же для `IPESystemConnector`. Признак «содержит» редактор понимал наоборот, а вместо пустого ответа давал null.
    static int[] FindOld(string text, bool contains)
    {
        var found = string.IsNullOrEmpty(text) ? new int[0] : Find("plugin", text, !contains);
        return found.Length == 0 ? null : found;
    }

    static string Caption(Found p)
    {
        var old = p.Module as IPEPlugin;
        return (old != null ? old.Option.RegisterMenuText : ((IPXCPlugin)p.Module).MenuText) ?? "";
    }

    /// Сведения о плагине для `IPXSystemControl`.
    public static object[] About(Found p)
    {
        if (p == null) return null;
        return new object[] { p.Name, Caption(p), p.Version, p.Description, p.AssemblyPath, p.ClassName };
    }

    static int Count(string what) { return int.Parse(Link.Ask("count", what)[0]); }

    /// Спросить об окне редактора; непустой список его меняет.
    static int[] Window(string name, string what, IEnumerable<int> list = null)
    {
        var words = new List<string> { "window", name, what };
        if (list != null) words.Add(Link.Join(list));
        return Link.Floats(Link.Ask(words.ToArray())[0]).Select(x => (int)x).ToArray();
    }

    /// Какие тела или соединения видны в этом виде.
    public static bool[] Sight(string name, string kind, bool[] shown)
    {
        return Window(name, kind, shown == null ? null : shown.Select(v => v ? 1 : 0)).Select(v => v != 0).ToArray();
    }

    public static void Start(string[] places)
    {
        PXCBridge.BuilderInitialize(view);
        PXCBridge.PrimitiveBuilderInitialize(view);
        host = MakeHost();
        PEStaticBuilder.Builder = host.Builder;
        PEStaticBuilder.ShortBuilder = host.Builder.SC;
        PEStaticBuilder.Pmx = Maker.Whole;
        foreach (string place in places.Where(Directory.Exists))
            foreach (string path in Directory.GetFiles(place, "*.dll", SearchOption.AllDirectories)) Load(path, plugins, false);
        foreach (var p in plugins) Link.Send("plugin", p.Kind, p.AssemblyPath, p.ClassName, p.Menu, p.Version, p.Description, p.Ext);
        Link.Send("ready");

        var ui = new WindowsFormsSynchronizationContext();
        SynchronizationContext.SetSynchronizationContext(ui);
        Patience.Watch(ui);
        var reader = new Thread(() => Read(ui));
        reader.IsBackground = true;
        reader.Start();
        // Часть плагинов создаёт своё окно при запуске редактора и без этого потом не работает.
        ui.Post(_ => Boot(), null);
        Application.Run();
        foreach (var p in outside.Where(p => p.Kind == "cplugin").Concat(plugins)) Release(p);
    }

    static void Release(Found p)
    {
        var end = p.Module as IDisposable;
        try { if (end != null) end.Dispose(); } catch (Exception) { }
        try { Guests.Release(p.Module); } catch (Exception) { }
    }

    static void Read(SynchronizationContext ui)
    {
        var input = new StreamReader(Console.OpenStandardInput(), new UTF8Encoding(false));
        string line;
        while ((line = input.ReadLine()) != null)
        {
            var words = Link.Split(line);
            if (words[0] == "ok" || words[0] == "err") Link.Reply(words);
            else ui.Post(_ => Command(words), null);
        }
        // Редактор закрылся — без него окнам плагинов нечего делать. Но настройки они записывают, когда их
        // отпускают, и на это у них есть время.
        Link.Close();
        ui.Post(_ => Application.ExitThread(), null);
        Thread.Sleep(3000);
        Environment.Exit(0);
    }

    /// Плагины, открытые из окна «Загрузка внешних плагинов».
    static readonly List<Found> outside = new List<Found>();

    /// Новые плагины грузят копией из памяти: файл остаётся свободным, и его можно пересобрать и загрузить снова.
    static bool Renewed(string path)
    {
        return Encoding.ASCII.GetString(File.ReadAllBytes(path)).Contains("\0IPXCPlugin\0");
    }

    static void Load(string path, List<Found> into, bool renew)
    {
        try
        {
            string folder = Path.GetDirectoryName(path);
            if (!Entry.folders.Contains(folder)) Entry.folders.Add(folder);
            var assembly = renew && Renewed(path) ? Assembly.Load(File.ReadAllBytes(path)) : Assembly.LoadFrom(path);
            foreach (Type type in assembly.GetTypes().Where(t => t.IsClass && !t.IsAbstract && t.IsPublic && t.GetConstructor(Type.EmptyTypes) != null))
            {
                string kind = typeof(IPEPlugin).IsAssignableFrom(type) ? "plugin" : typeof(IPXCPlugin).IsAssignableFrom(type) ? "cplugin"
                    : typeof(IPEImportPlugin).IsAssignableFrom(type) ? "import" : typeof(IPEExportPlugin).IsAssignableFrom(type) ? "export"
                    : typeof(IPECheckerPlugin).IsAssignableFrom(type) ? "check" : null;
                if (kind == null) continue;
                object module = Activator.CreateInstance(type);
                var found = new Found { Kind = kind, AssemblyPath = path, ClassName = type.FullName, Module = module, Menu = type.Name, Name = type.Name, Version = "", Description = "" };
                if (kind == "plugin")
                {
                    var p = (IPEPlugin)module;
                    found.Name = p.Name; found.Version = p.Version; found.Description = p.Description; found.Option = p.Option;
                    found.Menu = !p.Option.RegisterMenu ? "" : p.Option.RegisterMenuText != "" ? p.Option.RegisterMenuText : p.Name;
                }
                if (kind == "cplugin")
                {
                    var p = (IPXCPlugin)module;
                    found.Name = p.Name; found.Version = p.Version; found.Description = p.Description;
                    found.Menu = string.IsNullOrEmpty(p.MenuText) ? p.Name : p.MenuText;
                    found.Option = new PEPluginOption(false, true, found.Menu);
                }
                if (kind == "import") { found.Menu = ((IPEImportPlugin)module).Caption; found.Ext = ((IPEImportPlugin)module).Ext; }
                if (kind == "export") { found.Menu = ((IPEExportPlugin)module).Caption; found.Ext = ((IPEExportPlugin)module).Ext; }
                into.Add(found);
            }
        }
        catch (Exception e)
        {
            var load = e as ReflectionTypeLoadException;
            var causes = load == null ? new Exception[0] : load.LoaderExceptions.Where(x => x != null).ToArray();
            string text = causes.Length == 0 ? e.Message : string.Concat(causes.Select(x => x.Message + "\n"));
            if (causes.Length > 0) e = causes[0];
            // Рядом с плагином лежат и библиотеки не для .NET: новый вид о них молчит.
            if (Entry.Blocked(e)) Link.Send("blocked", path);
            else Link.Send("bad", path, text, e is BadImageFormatException ? "" : (e.InnerException ?? e).Message);
        }
    }

    static void Boot()
    {
        foreach (var p in Of("plugin").Where(p => p.Option != null && p.Option.Bootup))
        {
            try { ((IPEPlugin)p.Module).Run(new RunArgs { ModulePath = p.AssemblyPath, Host = host, IsBootup = true }); }
            catch (Exception e) { Link.Send("error", p.Menu, e.Message); }
        }
    }

    static void Command(string[] words)
    {
        if (words[0] == "quit") { Application.ExitThread(); return; }
        if (words[0] == "event") { Guests.Event(words); return; }
        if (words[0] == "menus") { Keyboard.CloseMenus(); return; }
        if (words[0] == "load" || words[0] == "release")
        {
            foreach (var p in outside.Where(p => p.Kind == "cplugin")) Release(p);
            outside.Clear();
            if (words[0] == "release") return;
            if (File.Exists(words[1])) Load(words[1], outside, true);
            foreach (var p in outside.Where(p => p.Kind == "plugin" || p.Kind == "cplugin"))
                Link.Send("outside", p.Kind, p.AssemblyPath, p.ClassName, p.Menu == "" ? p.Name : p.Menu, p.Version, p.Description, "");
            Link.Send("loaded", words[1]);
            return;
        }
        var found = outside.Concat(plugins).FirstOrDefault(p => p.AssemblyPath == words[1] && p.ClassName == words[2]);
        if (found == null) return;
        if (words[0] == "verify") { Verify(found, words[3]); return; }
        try
        {
            var args = new RunArgs { ModulePath = found.AssemblyPath, Host = host };
            if (words[0] == "run") Run(found);
            if (words[0] == "start" && found.Kind == "cplugin") Run(found);
            else if (words[0] == "start")
            {
                // Сначала часть, которую плагин выполняет при запуске редактора, потом сама работа.
                if (found.Option != null && found.Option.Bootup) ((IPEPlugin)found.Module).Run(new RunArgs { ModulePath = found.AssemblyPath, Host = host, IsBootup = true });
                if (found.Option != null && found.Option.RegisterMenu && words[3] == "1") Run(found);
            }
            if (words[0] == "import")
            {
                var pmx = ((IPEImportPlugin)found.Module).Import(words[3], args);
                // Плагины молчат о своих ошибках и просто ничего не возвращают.
                if (pmx == null) { Link.Send("empty", found.Menu, words[3]); return; }
                {
                    string path = Path.Combine(Path.GetTempPath(), "Sabi", "import-" + System.Diagnostics.Process.GetCurrentProcess().Id + ".pmx");
                    Directory.CreateDirectory(Path.GetDirectoryName(path));
                    Model.Write(pmx, path);
                    Link.Send("imported", path, words[3]);
                }
            }
            if (words[0] == "export") ((IPEExportPlugin)found.Module).Export(words.Length > 4 ? Model.Read(words[4]) : Model.Current(), words[3], args);
            if (words[0] == "check")
                foreach (var note in ((IPECheckerPlugin)found.Module).CheckPmx(Model.Current())) Link.Send("note", found.Menu, note.Text);
            Link.Send("done", found.Menu);
        }
        catch (Exception e) { Link.Send("error", found.Menu, e.Message); }
    }

    // Для окна «Проверка состояния PMX». Об ошибке плагина старый редактор молчит.
    static void Verify(Found found, string turn)
    {
        try
        {
            var notes = ((IPECheckerPlugin)found.Module).CheckPmx(Model.Current());
            if (notes == null) return;
            foreach (var note in notes) Link.Send("checked", turn, note.Filter.ToString(), note.Text ?? "");
        }
        catch (Exception) { }
    }

    public static void Run(Found found)
    {
        if (found.Kind == "cplugin") ((IPXCPlugin)found.Module).Run(new RunCArgs { ModulePath = found.AssemblyPath, Connector = view });
        else ((IPEPlugin)found.Module).Run(new RunArgs { ModulePath = found.AssemblyPath, Host = host });
    }

    static Dictionary<string, Func<object[], object>> Table() { return new Dictionary<string, Func<object[], object>>(); }

    /// Настройки вида: у 3D-окна, у «Дополнительного» и у «Трансформации» они свои.
    static Dictionary<string, Func<object[], object>> Look(string window, Func<IPEVector3, string> words)
    {
        string form = window == "" ? "display" : "display:" + window;
        var look = Form(form, false);
        look["get_SelectedTabPage"] = a => Window(form, "page")[0];
        look["set_SelectedTabPage"] = a => { Window(form, "page", new[] { (int)a[0] }); return null; };
        Func<string, string, float[]> option = (name, value) => Link.Floats(Link.Ask("view", name, value, window)[0]);
        foreach (var pair in new Dictionary<string, string> { { "BackColor", "background" }, { "LightColor", "light" }, { "AmbientColor", "ambient" }, { "NonWeightingVertexColor", "none_color" }, { "VertexPointColor", "dot_color" },
            { "SelectedVertexPointColor", "mark_color" }, { "NormalColor", "normal_color" }, { "SelectedNormalColor", "chosen_normal_color" } })
        {
            string name = pair.Value;
            look["get_" + pair.Key] = a => { var v = option(name, "").Select(x => (int)Math.Round(Math.Max(0, Math.Min(1, x)) * 255)).ToArray(); return Color.FromArgb(v[0], v[1], v[2]); };
            look["set_" + pair.Key] = a => { var c = (Color)a[0]; option(name, string.Join(",", new[] { c.R, c.G, c.B }.Select(x => Link.Text(x / 255f)))); return null; };
        }
        foreach (var pair in new Dictionary<string, string> { { "Visible_Bone", "bones" }, { "Visible_Vertex", "points" }, { "Visible_Normal", "normals" }, { "Visible_Body", "bodies" }, { "Visible_Joint", "joints" }, { "Edge", "edges" },
            { "Visible_SelectedVertex", "marks" }, { "Visible_UnvisibleVertex", "hidden_bones" }, { "Visible_SelectedFace", "chosen_faces" }, { "Visible_SelectedNormal", "chosen_normals" },
            { "Visible_SolidBody", "solids" }, { "Visible_WeightMap", "weights" }, { "OnlyWeighting", "weighted_only" }, { "ColorBlending", "shaded" } })
        {
            string name = pair.Value;
            look["get_" + pair.Key] = a => option(name, "")[0] != 0;
            look["set_" + pair.Key] = a => { option(name, (bool)a[0] ? "1" : "0"); return null; };
        }
        foreach (var pair in new Dictionary<string, string> { { "NormalLength", "normal_length" }, { "EdgeSize", "edge_scale" }, { "Perspective", "fov" }, { "VertexPointSize", "dot_size" }, { "JointPointSize", "joint_size" } })
        {
            string name = pair.Value;
            look["get_" + pair.Key] = a => option(name, "")[0];
            look["set_" + pair.Key] = a => { option(name, Link.Text((float)a[0])); return null; };
        }
        foreach (var pair in new Dictionary<string, string> { { "AAType", "smooth" }, { "FillMode", "fill" }, { "ToonType", "toon" } })
        {
            string name = pair.Value;
            var type = typeof(IPEViewSettingConnector).GetProperty(pair.Key).PropertyType;
            look["get_" + pair.Key] = a => Enum.ToObject(type, (int)option(name, "")[0]);
            look["set_" + pair.Key] = a => { option(name, Convert.ToInt32(a[0]).ToString(CultureInfo.InvariantCulture)); return null; };
        }
        // Размера модели в настройках старого редактора тоже нет: он всегда отвечал единицей.
        look["get_ModelSize"] = a => 1f;
        look["set_ModelSize"] = a => null;
        look["InitializeLight"] = a => { Link.Ask("view", "light_reset", "", window); return null; };
        look["InitializeViewSetting"] = a => { Link.Ask("view", "reset", "", window); return null; };
        look["LoadViewSetting"] = a => Link.Ask("view", "load", (string)a[0], window)[0] == "1";
        look["SaveViewSetting"] = a => { Link.Ask("view", "save", (string)a[0], window); return null; };
        look["get_LightDirection"] = a => { var v = option("direction", ""); return new V3(v[0], v[1], v[2]); };
        look["set_LightDirection"] = a => { option("direction", words((IPEVector3)a[0])); return null; };
        return look;
    }

    /// «Проигрыватель движений».
    static void Player(Dictionary<string, Func<object[], object>> form)
    {
        Func<string[], bool> ask = w =>
        {
            var reply = Link.Ask(new[] { "player" }.Concat(w).ToArray());
            if (reply.Length == 0) Link.Missing("IPEPMDViewConnector.VmdView");
            return reply.Length > 0 && reply[0] == "1";
        };
        form["BootupVmdView"] = a =>
        {
            if (a.Length == 0) { ask(new[] { "open" }); return null; }
            var pmd = a[0] as IPEPmd;
            var pmx = pmd != null ? Old.Into(pmd) : a[0] as IPXPmx;
            var vmd = a[1] as PEPlugin.Vmd.IPEVmd;
            // Запись может сменить путь движения на временный, поэтому настоящий берётся до неё.
            string named = vmd == null ? "" : vmd.FilePath;
            string model = pmx == null ? "" : Link.Save("player-*.pmx", path => Model.Write(pmx, path));
            string motion = vmd == null ? "" : Link.Save("player-*.vmd", path => vmd.ToFile(path, false));
            ask(new[] { "open", model, pmd != null ? pmd.FilePath : pmx == null ? "" : pmx.FilePath, motion, named });
            return null;
        };
        form["PlayVmdView"] = a => { ask(new[] { "play" }); return null; };
        form["StopVmdView"] = a => { ask(new[] { "stop" }); return null; };
        form["get_IsVmdViewBootup"] = a => ask(new[] { "booted" });
        foreach (var pair in new Dictionary<string, string> { { "ShowBoneVmdView", "bones" }, { "EnableCameraVmdView", "camera" } })
        {
            string name = pair.Value;
            form["get_" + pair.Key] = a => ask(new[] { name });
            form["set_" + pair.Key] = a => { ask(new[] { name, (bool)a[0] ? "1" : "0" }); return null; };
        }
        form["SetVmeEvent"] = a =>
        {
            int begin = (int)a[1], end = (int)a[2];
            if (!ask(new[] { "booted" })) return null;
            var vme = a[0] as PEPlugin.Vme.IPEVme;
            var result = vme != null ? vme.Run(begin, end) : a[0] as PEPlugin.Vme.IPEVmeResult;
            if (result == null || end < begin) return null;
            ask(new[] { "event", Link.Save("player-*.vme", path => Shots(result, path)), (end - begin + 1).ToString(CultureInfo.InvariantCulture) });
            return null;
        };
    }

    /// Кадры событий VME: сколько чего, затем сами числа.
    static void Shots(PEPlugin.Vme.IPEVmeResult result, string path)
    {
        int bones = result.EnableBone ? Math.Max(0, result.BoneCount) : 0, morphs = result.EnableMorph ? Math.Max(0, result.MorphCount) : 0;
        using (var file = new BinaryWriter(File.Create(path)))
        {
            foreach (int v in new[] { result.FrameCount, bones, morphs, result.EnableCamera ? 1 : 0, result.EnableLight ? 1 : 0 }) file.Write(v);
            Action<SlimDX.Vector3> three = v => { file.Write(v.X); file.Write(v.Y); file.Write(v.Z); };
            for (int frame = result.StartFrame; frame < result.StartFrame + result.FrameCount; frame++)
            {
                for (int i = 0; i < bones; i++)
                {
                    var bone = result.Bone(frame, i);
                    three(bone.T);
                    file.Write(bone.R.X); file.Write(bone.R.Y); file.Write(bone.R.Z); file.Write(bone.R.W);
                    three(bone.S);
                }
                for (int i = 0; i < morphs; i++) file.Write(result.Morph(frame, i).V);
                if (result.EnableCamera)
                {
                    var camera = result.Camera(frame);
                    three(camera.Pos); three(camera.Tgt); three(camera.Up);
                    file.Write(camera.FOV);
                }
                if (result.EnableLight) { var light = result.Light(frame); three(light.C); three(light.D); }
            }
        }
    }

    /// Окно редактора; `wide` — то, у которого есть ещё размер, состояние и своя видимость тел и соединений.
    static Dictionary<string, Func<object[], object>> Form(string name, bool wide)
    {
        var form = Table();
        form["get_Visible"] = a => Window(name, "visible")[0] != 0;
        form["set_Visible"] = a => { Window(name, "visible", new[] { (bool)a[0] ? 1 : 0 }); return null; };
        form["get_Location"] = a => { var v = Window(name, "place"); return new Point(v[0], v[1]); };
        form["set_Location"] = a => { var p = (Point)a[0]; Window(name, "place", new[] { p.X, p.Y }); return null; };
        form["Focus"] = a => Window(name, "focus")[0] != 0;
        if (!wide) return form;
        form["UpdateView"] = a => { Window(name, "update"); return null; };
        form["get_Size"] = a => { var v = Window(name, "size"); return new Size(v[0], v[1]); };
        form["set_Size"] = a => { var s = (Size)a[0]; Window(name, "size", new[] { s.Width, s.Height }); return null; };
        form["get_WindowState"] = a => (FormWindowState)Window(name, "state")[0];
        form["set_WindowState"] = a => { Window(name, "state", new[] { (int)(FormWindowState)a[0] }); return null; };
        foreach (var pair in new Dictionary<string, string> { { "Body", "bodies" }, { "Joint", "joints" } })
        {
            string kind = pair.Value;
            form["Get" + pair.Key + "Visibles"] = a => Sight(name, kind, null);
            form["Set" + pair.Key + "Visibles"] = a => { Sight(name, kind, (bool[])a[0]); return null; };
        }
        return form;
    }

    /// Открыть файл вместо модели; вернуться, когда дальше уже новая. Вышло ли — ответ, а сбой чтения — исключение.
    static bool Open(string path)
    {
        // Новый вид открывает сам и может сначала спросить о несохранённом.
        // Размер файла .x редактор, как и прежний, спросит у человека.
        return Link.Ask("open", path).Length == 0 || Bring(path, "size");
    }

    /// Открыть файл или добавить его к модели. Как и старый редактор, сначала спросить плагины импорта.
    static bool Bring(string path, string how)
    {
        string end = Path.GetExtension(path).ToLowerInvariant();
        var plugin = Of("import").FirstOrDefault(p => end != "" && p.Ext.ToLowerInvariant().TrimStart('*') == end);
        string read = "";
        if (plugin != null)
        {
            var pmx = ((IPEImportPlugin)plugin.Module).Import(path, new RunArgs { ModulePath = plugin.AssemblyPath, Host = host });
            if (pmx == null) throw new InvalidDataException(path);
            read = Link.Save("bring-*.pmx", to => Model.Write(pmx, to));
        }
        return Link.Ask("bring", how, path, read)[0] == "1";
    }

    /// Вопрос к дочернему окну; в новом виде такого окна нет, и ответа — тоже.
    static string Tool(string window, string what, string value = null)
    {
        var reply = value == null ? Link.Ask(window, what) : Link.Ask(window, what, value);
        if (reply.Length == 0) Link.Missing(window + "." + what);
        return reply.Length == 0 ? "" : reply[0];
    }

    static void Number(Dictionary<string, Func<object[], object>> form, string property, string window, string what)
    {
        form["get_" + property] = a => { string v = Tool(window, what); return v == "" ? 0 : int.Parse(v); };
        form["set_" + property] = a => { Tool(window, what, Convert.ToInt32(a[0]).ToString(CultureInfo.InvariantCulture)); return null; };
    }

    static void Flag(Dictionary<string, Func<object[], object>> form, string property, string window, string what)
    {
        form["get_" + property] = a => Tool(window, what) == "1";
        form["set_" + property] = a => { Tool(window, what, (bool)a[0] ? "1" : "0"); return null; };
    }

    /// «Маскировка».
    static Dictionary<string, Func<object[], object>> Parts()
    {
        var form = Form("mask", false);
        Number(form, "RangeBegin", "mask", "from");
        Number(form, "RangeEnd", "mask", "to");
        Flag(form, "SelectedPartsVisible", "mask", "parts");
        Flag(form, "BoneSelected", "mask", "sync");
        form["get_SelectObject"] = a => { string v = Tool("mask", "object"); return (PartsSelectObject)(v == "" ? 0 : int.Parse(v)); };
        form["set_SelectObject"] = a => { Tool("mask", "object", ((int)(PartsSelectObject)a[0]).ToString(CultureInfo.InvariantCulture)); return null; };
        foreach (var pair in new Dictionary<string, string> { { "Material", "materials" }, { "Bone", "bones" }, { "Expression", "morphs" } })
        {
            string kind = pair.Value;
            form["get_" + pair.Key + "ItemsCount"] = a => Count(kind);
            Number(form, "Selected" + pair.Key + "Index", "mask", "row:" + kind);
            form["GetChecked" + pair.Key + "Indices"] = a => Link.Indices(Tool("mask", "checks:" + kind));
            form["SetChecked" + pair.Key + "Indices"] = a => { Tool("mask", "checks:" + kind, Link.Join((int[])a[0])); return null; };
        }
        return form;
    }

    /// «Параметры объекта».
    static Dictionary<string, Func<object[], object>> Shape(Func<IPEVector3, string> words)
    {
        var form = Form("object", false);
        // Кроме вершин, окно ничего другого давно не правило.
        form["get_EditObject"] = a => Enum.ToObject(typeof(IPEVertexEditConnector).GetProperty("EditObject").PropertyType, 0);
        form["set_EditObject"] = a => null;
        foreach (var pair in new Dictionary<string, string> { { "MoveOffset", "step:0" }, { "RotateOffset", "step:1" }, { "ScaleOffset", "step:2" }, { "RotateNormalOffset", "step:3" },
            { "NormalAxisMoveOffset", "step:4" }, { "MoveNormalAxisValue", "along" } })
        {
            string name = pair.Value;
            form["get_" + pair.Key] = a => { string v = Tool("object", name); return v == "" ? 0f : Link.Number(v); };
            form["set_" + pair.Key] = a => { Tool("object", name, Link.Text((float)a[0])); return null; };
        }
        foreach (var pair in new Dictionary<string, string> { { "ControlYDirection", "upright" }, { "NormalControlXDirection", "across" }, { "CenterOrigin", "centre" }, { "MirrorMode", "mirror" } })
            Flag(form, pair.Key, "object", pair.Value);
        foreach (var pair in new Dictionary<string, string> { { "MoveValue", "shift" }, { "RotateValue", "turn" }, { "ScaleValue", "factors" }, { "CenterValue", "origin" }, { "RotateNormalValue", "normal" } })
        {
            string name = pair.Value;
            form["get_" + pair.Key] = a => { var v = Link.Floats(Tool("object", name)); return v.Length < 3 ? new V3(0f, 0f, 0f) : new V3(v[0], v[1], v[2]); };
            form["set_" + pair.Key] = a => { Tool("object", name, words((IPEVector3)a[0])); return null; };
        }
        foreach (var pair in new Dictionary<string, string> { { "Move", "move" }, { "Rotate", "turn" }, { "Scaling", "scale" }, { "RotateNormal", "normal" }, { "MoveNormalAxis", "along" } })
        {
            string name = "do:" + pair.Value;
            form[pair.Key] = a => { Tool("object", name, a.Length == 0 ? "" : a[0] is float ? Link.Text((float)a[0]) : words((IPEVector3)a[0])); return null; };
        }
        form["GetVertexMemory"] = a => Link.Indices(Tool("object", "memory:" + a[0]));
        form["SetVertexMemory"] = a => { if ((int)a[0] >= 0 && (int)a[0] < 5) Tool("object", "memory:" + a[0], a[1] == null ? "-" : Link.Join((int[])a[1])); return null; };
        return form;
    }

    /// «Помощник выделения».
    static Dictionary<string, Func<object[], object>> Sets()
    {
        var form = Form("sets", false);
        form["GetSelectedCurrentVertex"] = a => { Tool("sets", "take"); return null; };
        form["SelectVertex"] = a => { Tool("sets", "choose"); return null; };
        form["GetVertexIndices"] = a => Link.Indices(Tool("sets", "vertices"));
        form["SetVertexIndices"] = a => { Tool("sets", "vertices", Link.Join((int[])a[0])); return null; };
        return form;
    }

    /// «Рисование веса».
    static Dictionary<string, Func<object[], object>> Paint()
    {
        var form = Form("paint", false);
        Flag(form, "Drawing", "paint", "draw");
        Flag(form, "IsGradation", "paint", "fade");
        Flag(form, "Spray", "paint", "spray");
        Flag(form, "SprayOffset", "paint", "plus");
        Number(form, "WeightValue", "paint", "weight");
        Number(form, "SprayPower", "paint", "power");
        Number(form, "SprayInterval", "paint", "interval");
        // Размера кисти у окна давно нет.
        form["get_DrawSize"] = a => 0;
        form["set_DrawSize"] = a => null;
        foreach (var pair in new Dictionary<string, string> { { "BeginDraw", "draw:1" }, { "EndDraw", "draw:0" }, { "SprayOn", "spray:1" }, { "SprayOff", "spray:0" } })
        {
            var words = pair.Value.Split(':');
            form[pair.Key] = a => { Tool("paint", words[0], words[1]); return null; };
        }
        return form;
    }

    static IPEPluginHost MakeHost()
    {
        var pmx = Table();
        pmx["get_CurrentPath"] = a => Link.Ask("path")[0];
        pmx["set_CurrentPath"] = a => { Link.Ask("path", (string)a[0]); return null; };
        pmx["GetCurrentState"] = a => Model.Current();
        pmx["Update"] = Model.Update;
        pmx["LockUndo"] = a => { Model.Lock(true); return null; };
        pmx["UnlockUndo"] = a => { Model.Lock(false); return null; };

        var pmd = Table();
        foreach (string same in new[] { "get_CurrentPath", "set_CurrentPath", "LockUndo", "UnlockUndo" }) pmd[same] = pmx[same];
        pmd["GetCurrentState"] = a => Old.From(Model.Current());
        pmd["Update"] = Model.UpdateOld;
        pmd["GetCurrentStateEx"] = a => Linked.Make(new object[] { Old.From(Model.Current()) });
        pmd["UpdateEx"] = a => Model.UpdateOld(new object[] { Linked.ToPmd((IPEXPmd)a[0]) });

        var sc = Table();
        var builder = Table();
        Action<string, Func<object[], object>> make = (name, how) => { sc[name] = how; builder["Create" + name] = how; };
        Func<object[], int, float> f = (a, i) => a.Length > i ? (float)a[i] : 0f;
        sc["V2"] = builder["CreateVector2"] = a => new V2(f(a, 0), f(a, 1));
        sc["V3"] = builder["CreateVector3"] = a => new V3(f(a, 0), f(a, 1), f(a, 2));
        sc["V4"] = builder["CreateVector4"] = a => new V4(f(a, 0), f(a, 1), f(a, 2), f(a, 3));
        make("Header", a => Fake.Fresh(typeof(IPEHeader)));
        make("Vertex", a => Fake.Data(typeof(IPEVertex)));
        make("Material", a => Fake.Fresh(typeof(IPEMaterial)));
        make("Bone", a => Fake.Fresh(typeof(IPEBone)));
        make("IK", a => Fake.Fresh(typeof(IPEIK)));
        make("Expression", a => Fake.Fresh(typeof(IPEExpression)));
        make("ExpressionOffset", a => Fake.Data(typeof(IPEExpressionOffset)));
        make("FrameBone", a => Fake.Data(typeof(IPEFrameBone)));
        make("Body", a => Fake.Fresh(typeof(IPEBody)));
        make("Joint", a => Fake.Fresh(typeof(IPEJoint)));
        make("Pmd", a =>
        {
            if (a.Length == 0) return Old.From(PXCBridge.Builder.Pmx());
            var read = Model.Read(Link.Ask("convert", (string)a[0])[0]);
            read.FilePath = (string)a[0];
            return Old.From(read);
        });
        make("XPmd", Linked.Make);
        foreach (var kind in new[] { typeof(IPEXFace), typeof(IPEXMaterial), typeof(IPEXBone), typeof(IPEXIK), typeof(IPEXExpression), typeof(IPEXExpressionOffset),
            typeof(IPEXFrameBone), typeof(IPEXBody), typeof(IPEXJoint) })
        {
            var own = kind;
            make(own.Name.Substring(3), a => Fake.Fresh(own));
        }
        make("XVertex", a => { var v = (IPEXVertex)Fake.Data(typeof(IPEXVertex)); v.Weight = 100; return v; });
        make("Vmd", Motion.Make);
        make("VmdIPL", a => new Curve());
        make("VmdBoneKey", a => a.Length == 0 ? new BoneKey() : new BoneKey((int)a[0], (int)a[1], (V3)a[2], (Q)a[3]));
        make("VmdMorphKey", a => a.Length == 0 ? new MorphKey() : new MorphKey { FrameIndex = (int)a[0], MorphIndex = (int)a[1], Value = (float)a[2] });
        sc["VmdCameraKey"] = builder["CreateVmdBasCameraKey"] = a => new CameraKey();
        make("VmdLightKey", a => new LightKey());
        make("VmdSelfShadowKey", a => new ShadowKey());
        make("VmdBonePoseState", PoseState.Make);
        make("Vme", Show.Make);
        make("VmeGroup", a => new AnyGroup());
        make("VmePath", a => new Path3());
        var shortBuilder = Fake.Make<IPEShortBuilder>(sc);
        builder["get_SC"] = a => shortBuilder;
        builder["get_Pmx"] = a => Maker.Whole;

        var form = Table();
        Func<object[], object> nothing = a => null;
        foreach (var pair in new Dictionary<string, string> { { "Vertex", "vertices" }, { "Face", "faces" }, { "Material", "materials" }, { "Bone", "bones" },
            { "Expression", "morphs" }, { "Morph", "morphs" }, { "FrameBone", "frames" }, { "Node", "frames" }, { "Body", "bodies" }, { "Joint", "joints" } })
        {
            string kind = pair.Value;
            form["get_" + pair.Key + "ItemsCount"] = a => Count(kind);
            form["get_Selected" + pair.Key + "Index"] = a => Model.Selected(kind).DefaultIfEmpty(-1).First();
            form["set_Selected" + pair.Key + "Index"] = a => { Model.Select(kind, (int)a[0] < 0 ? new int[0] : new[] { (int)a[0] }); return null; };
        }
        // Списка IK у старого редактора давно не было, и отвечал он за него всегда одинаково.
        form["get_IKItemsCount"] = a => 0;
        form["get_SelectedIKIndex"] = a => -1;
        form["set_SelectedIKIndex"] = nothing;
        // Списки внутри показанной кости, морфа и рамки.
        foreach (var pair in new Dictionary<string, string> { { "IKLink", "links" }, { "ExpressionOffset", "offsets" }, { "FrameBone_Bone", "items" }, { "NodeElement", "items" } })
        {
            string inner = pair.Value;
            form["get_" + pair.Key + "ItemsCount"] = a => int.Parse(Link.Ask("inner", inner)[0]);
            form["get_Selected" + pair.Key + "Index"] = a => int.Parse(Link.Ask("inner", inner)[1]);
            form["set_Selected" + pair.Key + "Index"] = a => { Link.Ask("inner", inner, ((int)a[0]).ToString(CultureInfo.InvariantCulture)); return null; };
        }
        form["get_FrameExpressionItemsCount"] = a => int.Parse(Link.Ask("inner", "faces")[0]);
        form["get_SelectedFrameExpressionIndex"] = form["get_SelectedNodeIndex"] = form["get_SelectedFrameBoneIndex"];
        form["set_SelectedFrameExpressionIndex"] = form["set_SelectedNodeIndex"] = form["set_SelectedFrameBoneIndex"];
        form["GetSelectedMaterialIndices"] = a => Model.Selected("materials");
        form["SetSelectedMaterialIndices"] = a => { Model.Select("materials", (int[])a[0]); return null; };
        form["get_UndoCount"] = a => Count("undo");
        form["get_RedoCount"] = a => Count("redo");
        form["Undo"] = a => { Link.Ask("undo"); return null; };
        form["Redo"] = a => { Link.Ask("redo"); return null; };
        form["OpenPMXFile"] = form["OpenPMDFile"] = a => Open((string)a[0]);
        form["SavePMXFile"] = a => { Link.Ask("copy", "pmx", (string)a[0]); return null; };
        form["SavePMDFile"] = a => { Link.Ask("copy", "pmd", (string)a[0]); return null; };
        form["InitializePMX"] = form["InitializePMD"] = a => { Link.Ask("new"); return null; };
        // Здесь плагинов импорта редактор не спрашивал.
        form["ImportXFile"] = a => Link.Ask("bring", "open", (string)a[0], "")[0] == "1";
        form["AppendPMDFile"] = form["AppendXFile"] = a => { Bring((string)a[0], "add"); return true; };
        form["Close"] = a => { Link.Ask("close"); return null; };
        form["SaveMaterialName"] = nothing;
        foreach (var pair in new Dictionary<string, string> { { "TopMost", "topmost" }, { "EnableTexUpdateWatch", "watch" } })
        {
            string name = pair.Value;
            form["get_" + pair.Key] = a => Link.Ask(name)[0] == "1";
            form["set_" + pair.Key] = a => { Link.Ask(name, (bool)a[0] ? "1" : "0"); return null; };
        }
        // Списки и вид редактор обновляет сам.
        form["UpdateList"] = nothing;
        form["get_EnableFacePage"] = a => false;
        form["set_EnableFacePage"] = form["set_PmxFormActivate"] = nothing;
        form["get_PmxFormActivate"] = a => true;
        // Те же цвета, какими редактор помечает строки своих списков.
        foreach (var pair in new Dictionary<string, string> { { "BodyGroup", "groups" }, { "BoneKind", "bones" }, { "ExpressionCategory", "panels" }, { "BodyMode", "modes" } })
        {
            string kind = pair.Value;
            form["Get" + pair.Key + "Colors"] = a =>
            {
                var v = Link.Indices(Link.Ask("colors", kind)[0]);
                return Enumerable.Range(0, v.Length / 3).Select(i => Color.FromArgb(v[i * 3], v[i * 3 + 1], v[i * 3 + 2])).ToArray();
            };
        }

        form["get_Location"] = a => { var v = Window("main", "place"); return new Point(v[0], v[1]); };
        form["set_Location"] = a => { var p = (Point)a[0]; Window("main", "place", new[] { p.X, p.Y }); return null; };
        form["get_SelectedTabPage"] = a => Window("main", "page")[0];
        form["set_SelectedTabPage"] = a => { Window("main", "page", new[] { (int)a[0] }); return null; };

        var pmxView = Form("view", true);
        foreach (var pair in new Dictionary<string, string> { { "Vertex", "vertices" }, { "Face", "faces" }, { "Bone", "bones" }, { "Body", "bodies" }, { "Joint", "joints" } })
        {
            string kind = pair.Value;
            pmxView["GetSelected" + pair.Key + "Indices"] = a => Model.Selected(kind);
            pmxView["SetSelected" + pair.Key + "Indices"] = a => { Model.Select(kind, (int[])a[0]); return null; };
        }
        pmxView["GetSelectedFaceIndices"] = a => Model.Corners();
        pmxView["SetSelectedFaceIndices"] = a => { Model.SelectCorners((int[])a[0]); return null; };
        // Вершины, видимые в 3D-виде: остальные скрыты маской.
        pmxView["GetVertexIndices"] = a => Model.Selected("unmasked");
        pmxView["SetVertexIndices"] = a => { Model.Select("unmasked", (int[])a[0]); return null; };
        foreach (var pair in new Dictionary<string, string> { { "Body", "bodies" }, { "Joint", "joints" } })
        {
            string kind = pair.Value;
            pmxView["get_Selected" + pair.Key + "Index"] = form["get_Selected" + pair.Key + "Index"];
            pmxView["set_Selected" + pair.Key + "Index"] = form["set_Selected" + pair.Key + "Index"];
        }
        pmxView["get_BodyVisible"] = a => Sight("view", "bodies", null);
        foreach (string part in new[] { "", "_Vertex", "_Bone", "_Weight", "_Body", "_Joint", "_Material" }) pmxView["UpdateModel" + part] = nothing;
        pmxView["UpdateView"] = a => { Link.Ask("redraw"); return null; };
        pmxView["get_IsShaderMode"] = a => true;
        Player(pmxView);
        Func<string, V3> spot = what => { var v = Link.Floats(Link.Ask("camera", what)[0]); return new V3(v[0], v[1], v[2]); };
        pmxView["get_CameraRotateCenter"] = a => spot("pivot");
        pmxView["get_CameraTarget"] = a => spot("target");
        pmxView["get_CameraPosition"] = a => spot("position");
        pmxView["get_CameraUpVector"] = a => spot("up");
        Func<IPEVector3, string> words = v => string.Join(",", new[] { v.X, v.Y, v.Z }.Select(Link.Text));
        pmxView["set_CameraRotateCenter"] = a => { Link.Ask("pivot", words((IPEVector3)a[0])); return null; };
        pmxView["set_CameraTarget"] = a => { Link.Ask("look", words((IPEVector3)a[0])); return null; };
        pmxView["SetCameraView"] = a => { Link.Ask("look", string.Join(",", a.Cast<IPEVector3>().Select(words))); return null; };
        pmxView["set_CameraPosition"] = a => { Link.Ask("eye", words((IPEVector3)a[0])); return null; };
        pmxView["set_CameraUpVector"] = a => { Link.Ask("up", words((IPEVector3)a[0])); return null; };
        pmxView["get_EnableHandleEdit"] = a => Link.Ask("handle")[0] == "1";
        pmxView["set_EnableHandleEdit"] = a => { Link.Ask("handle", (bool)a[0] ? "1" : "0"); return null; };
        pmxView["UpdateModelSize"] = a => { Link.Ask("resize", Link.Text((float)a[0]), a.Length < 2 || (bool)a[1] ? "1" : "0"); return null; };
        pmxView["GetViewAxis"] = a =>
        {
            var v = Link.Floats(Link.Ask("camera", "axes")[0]);
            return Enumerable.Range(0, 3).Select(i => (IPEVector3)new V3(v[i * 3], v[i * 3 + 1], v[i * 3 + 2])).ToArray();
        };
        Func<string, M> matrix = what =>
        {
            var v = Link.Floats(Link.Ask("camera", what)[0]);
            var m = new M();
            for (int i = 0; i < 16; i++) typeof(M).GetProperty("M" + (i / 4 + 1) + (i % 4 + 1)).SetValue(m, v[i], null);
            return m;
        };
        pmxView["GetViewMatrix"] = a => matrix("view");
        pmxView["GetProjectionMatrix"] = a => matrix("projection");
        var viewProxy = Fake.Make<IPXPmxViewConnector>(pmxView);
        Show.Screen = viewProxy;

        var poseView = Fake.Make<IPETransformViewConnector>(Form("transform", true));
        var lookProxy = Fake.Make<IPEViewSettingConnector>(Look("", words));
        var poseLook = Fake.Make<IPEViewSettingConnector>(Look("transform", words));
        var help = Table();
        var subLook = Fake.Make<IPEViewSettingConnector>(Look("second", words));
        help["get_SubViewSetting"] = a => subLook;
        var subView = Fake.Make<IPESubViewConnector>(Form("second", true));
        help["get_SubView"] = a => subView;
        var objectSelect = Fake.Make<IPEObjectSelectConnector>(Form("select", false));
        help["get_ObjectSelect"] = a => objectSelect;
        var partsSelect = Fake.Make<IPEPartsSelectConnector>(Parts());
        help["get_PartsSelect"] = a => partsSelect;
        var vertexEdit = Fake.Make<IPEVertexEditConnector>(Shape(words));
        help["get_VertexEdit"] = a => vertexEdit;
        var extensionEdit = Fake.Make<IPEExtensionEditConnector>(Form("build", false));
        help["get_ExtensionEdit"] = a => extensionEdit;
        var weightEdit = Fake.Make<IPEWeightEditConnector>(Paint());
        help["get_WeightEdit"] = a => weightEdit;
        var vertexGuide = Fake.Make<IPEVertexGuideConnector>(Sets());
        help["get_VertexGuide"] = a => vertexGuide;
        var helpProxy = Fake.Make<IPXPmxViewHelper>(help);
        var views = Table();
        views["get_PmxViewSetting"] = views["get_PMDViewSetting"] = a => lookProxy;
        views["get_TransformViewSetting"] = a => poseLook;
        views["get_PMDViewHelper"] = views["get_PmxViewHelper"] = a => helpProxy;
        views["get_PmxView"] = views["get_PMDView"] = a => viewProxy;
        views["get_TransformView"] = a => poseView;
        var viewsProxy = Fake.Make<IPEViewConnector>(views);

        var system = Table();
        system["get_PEPluginAssemblyVersion"] = a => typeof(IPEPlugin).Assembly.GetName().Version;
        system["get_PEPluginAssemblyPath"] = a => typeof(IPEPlugin).Assembly.Location;
        system["get_DefaultPluginFolderPath"] = a => Path.Combine(Entry.root, "_plugin");
        system["get_HostApplicationPath"] = a => Path.Combine(Entry.root, "PmxEditor.exe");
        system["get_SlimDXAssemblyPath"] = a => Path.Combine(Entry.root, @"Lib\SlimDX", IntPtr.Size == 8 ? "x64" : "x86", "SlimDX.dll");
        system["get_RegisteredPluginCount"] = a => Of("plugin").Count;
        system["get_RegisteredCPluginCount"] = a => Of("cplugin").Count;
        system["GetPluginInfo"] = a => Of("plugin").ElementAtOrDefault((int)a[0]);
        system["GetCPluginInfo"] = a => Of("cplugin").ElementAtOrDefault((int)a[0]);
        system["RunPlugin"] = a => { Run(Of("plugin")[(int)a[0]]); return null; };
        system["RunCPlugin"] = a => { Run(Of("cplugin")[(int)a[0]]); return null; };
        system["FindRegisteredPluginsFromMenuText"] = a => FindOld((string)a[0], a.Length < 2 || (bool)a[1]);
        system["GetCPluginRunArgsClone"] = a => new RunCArgs { ModulePath = a.Length > 0 ? (string)a[0] : "", Connector = view };
        system["SetShareObject"] = a => { if (a[0] == null || a[1] == null || shared.ContainsKey((string)a[0])) return false; shared.Add((string)a[0], a[1]); return true; };
        system["GetShareObject"] = a => { object v; shared.TryGetValue((string)a[0], out v); if (a.Length > 1 && (bool)a[1]) shared.Remove((string)a[0]); return v; };
        system["RemoveShareObject"] = a => shared.Remove((string)a[0]);

        var pmxProxy = Fake.Make<IPXPmxConnector>(pmx);
        var pmdProxy = Fake.Make<IPEPmdConnector>(pmd);
        var formProxy = Fake.Make<IPEFormConnector>(form);
        var systemProxy = Fake.Make<IPESystemConnector>(system);
        var links = Table();
        links["get_Pmx"] = a => pmxProxy;
        links["get_Pmd"] = a => pmdProxy;
        links["get_Form"] = a => formProxy;
        links["get_View"] = a => viewsProxy;
        links["get_System"] = a => systemProxy;
        var linksProxy = Fake.Make<IPEConnector>(links);
        var builderProxy = Fake.Make<IPEBuilder>(builder);
        var top = Table();
        top["get_Name"] = a => "PmxEditor_PluginHost";
        top["get_Version"] = a => "1.0";
        top["get_Builder"] = a => builderProxy;
        top["get_Connector"] = a => linksProxy;
        return Fake.Make<IPEPluginHost>(top);
    }
}
