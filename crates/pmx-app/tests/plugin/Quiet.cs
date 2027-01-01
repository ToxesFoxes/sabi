// Пробные плагины для проверки моста: без единого окна.
using System.Drawing;
using System.Linq;
using System.Windows.Forms;
using PEPlugin;
using PEPlugin.Pmd;
using PEPlugin.Pmx;
using PEPlugin.SDX;
using PEPlugin.Vme;
using PXCPlugin;
using PXCPlugin.Event;
using PXCPlugin.UIModel;

/// Новый вид модели: поднимает выбранные кости и добавляет материал с гранью.
public class QuietPmx : PEPluginClass
{
    public QuietPmx() { m_option = new PEPluginOption(false, true, "Quiet PMX"); }
    public override void Run(IPERunArgs args)
    {
        var link = args.Host.Connector;
        var pmx = link.Pmx.GetCurrentState();
        foreach (int i in link.View.PmxView.GetSelectedBoneIndices()) pmx.Bone[i].Position.Y += 1f;
        var build = args.Host.Builder.Pmx;
        var material = build.Material();
        material.Name = "добавлен плагином";
        var face = build.Face();
        face.Vertex1 = pmx.Vertex[0]; face.Vertex2 = pmx.Vertex[1]; face.Vertex3 = pmx.Vertex[2];
        material.Faces.Add(face);
        pmx.Material.Add(material);
        link.Pmx.Update(pmx);
        link.View.PmxView.SetSelectedVertexIndices(new[] { 1, 2 });
        link.Form.UpdateList(UpdateObject.All);
        link.View.PmxView.UpdateModel();
        link.View.PmxView.UpdateView();
    }
}

/// Прежний вид модели: меняет одно имя и один сдвиг, остальное должно уцелеть.
public class QuietPmd : PEPluginClass
{
    public QuietPmd() { m_option = new PEPluginOption(false, true, "Quiet PMD"); }
    public override void Run(IPERunArgs args)
    {
        var link = args.Host.Connector;
        var pmd = link.Pmd.GetCurrentState();
        pmd.Bone[0].Name = "прежний вид";
        pmd.Vertex[0].Position.X = 5f;
        link.Pmd.Update(pmd);
    }
}

/// Ползунок: первая правка обычная, остальные под замком, как у «Управления цветом».
public class QuietSlider : PEPluginClass
{
    public QuietSlider() { m_option = new PEPluginOption(false, true, "Quiet slider"); }
    public override void Run(IPERunArgs args)
    {
        var link = args.Host.Connector.Pmd;
        var pmd = link.GetCurrentState();
        for (int i = 1; i <= 3; i++)
        {
            pmd.Material[0].Diffuse.X = i / 4f;
            // Эту часть плагин не называет, и она не записывается.
            pmd.Bone[0].Name = "лишнее";
            if (i > 1) link.LockUndo();
            link.Update(pmd, UpdateObject.Material, 0);
            if (i > 1) link.UnlockUndo();
        }
    }
}

/// Когда его отпускают, спрашивает редактор о его окнах и записывает ответ, как «Сохранять состояние окон».
public class QuietEnd : PEPluginClass
{
    IPEPluginHost host;
    public QuietEnd() { m_option = new PEPluginOption(true, false, "Quiet end"); }
    public override void Run(IPERunArgs args) { host = args.Host; }
    public override void Dispose()
    {
        var place = System.Environment.GetEnvironmentVariable("PMX_QUIET_END");
        if (host != null && !string.IsNullOrEmpty(place)) System.IO.File.WriteAllText(place, "page " + host.Connector.Form.SelectedTabPage);
        base.Dispose();
    }
}

public class QuietError : PEPluginClass
{
    public QuietError() { m_option = new PEPluginOption(false, true, "Quiet error"); }
    public override void Run(IPERunArgs args) { throw new System.Exception("так задумано"); }
}

/// Плоскость построителем фигур, как у импорта картинок, но об ошибке он не молчит.
public class QuietPlane : IPEImportPlugin
{
    public string Ext { get { return ".plane"; } }
    public string Caption { get { return "Plane"; } }
    public IPXPmx Import(string path, IPERunArgs args)
    {
        var pmx = PEStaticBuilder.Pmx.Pmx();
        pmx.Clear();
        pmx.Material.Add(args.Host.Builder.Pmx.Material());
        pmx.Primitive.AddPlane(0, new V3(), 2f, 1f, 1, 1, 0, true, pmx.Bone[0]);
        return pmx;
    }
}

/// Модель, собранная плагином с нуля.
public class QuietImport : IPEImportPlugin
{
    public string Ext { get { return ".quiet"; } }
    public string Caption { get { return "Quiet"; } }
    public IPXPmx Import(string path, IPERunArgs args)
    {
        var pmx = args.Host.Builder.Pmx.Pmx();
        pmx.Clear();
        pmx.ModelInfo.ModelName = System.IO.File.ReadAllText(path);
        return pmx;
    }
}

/// Своя модель в 3D-виде: её таскают левой кнопкой, двойной щелчок с Ctrl прячет, клавиша H возвращает.
/// Правку модели и новый выбор она показывает своим местом по Z.
public class QuietGuest : PXCPluginClass
{
    public override string Name { get { return "Quiet guest"; } }
    public override string MenuText { get { return "Quiet guest"; } }
    public override void Run(IPXCPluginRunArgs args)
    {
        base.Run(args);
        var link = args.Connector;
        var view = PXCBridge.ViewCtrl(link);
        var pmx = PXCBridge.Builder.Pmx();
        pmx.Clear();
        pmx.Bone.Add(PXCBridge.Builder.Bone());
        pmx.Material.Add(PXCBridge.Builder.Material());
        pmx.Material[0].Diffuse = new V4(1f, 1f, 1f, 1f);
        PXCBridge.PrimitiveBuilder.AddPlane(pmx, 0, new V3(), 4f, 4f, 1, 1, 0, true, pmx.Bone[0]);
        var model = PXCBridge.RegisterUIModel(link, pmx, "QuietGuest", null, true, true);
        using (var picture = new Bitmap(2, 2, System.Drawing.Imaging.PixelFormat.Format32bppArgb))
        {
            using (var g = Graphics.FromImage(picture)) g.Clear(Color.Lime);
            model.SetBitmapTexture(0, picture);
        }
        model.TopMost = true;
        // Незнакомую просьбу редактор молча пропускает.
        link.Connect(666, new[] { "чепуха" });
        link.Connect(666, new[] { "ErrMsg" });
        // Отпущенный плагин уносит свою модель.
        model.SetAutoRelease(this);
        model.SetBoneTranslate(0, new V3(0f, 0f, -1f));
        model.UpdateTransform();
        if (model.GetTransformedBonePosition(0).Z != -1f || !model.TopMost || model.Light) throw new System.Exception("ответы не сошлись");
        var events = PXCBridge.CreateEventConnector(link);
        var mouse = model.CreateEventListener(events);
        V3 start = new V3();
        V3 cursor = new V3();
        mouse.MouseDown += (s, e) => { var w = model.GetWorld(); start = new V3(w.M41, w.M42, w.M43); cursor = view.VCursorPosition; view.VCursorPosition = start; };
        mouse.MouseDrag += (s, e) =>
        {
            if (e.Button != MouseButtons.Left) return;
            var w = model.GetWorld();
            w.M41 = start.X + e.VDrag.X; w.M42 = start.Y + e.VDrag.Y; w.M43 = start.Z + e.VDrag.Z;
            model.SetWorld(w);
        };
        mouse.MouseDragEnd += (s, e) => { view.VCursorPosition = cursor; };
        mouse.MouseDoubleClick += (s, e) => { if ((Control.ModifierKeys & Keys.Control) != 0) model.Visible = false; };
        var all = events.CreateViewEventListener();
        all.KeyDown += (s, e) => { if (e.KeyCode == Keys.H) model.Visible = true; };
        all.ModelUpdated += (s, e) => { var w = model.GetWorld(); w.M43 = 7f; model.SetWorld(w); };
        all.ObjectSelected += (s, e) => { var w = model.GetWorld(); w.M43 = 5f; model.SetWorld(w); };
    }
}

/// Прежний вид модели целиком: морфы всех видов, тени, рамки, виды костей и новые части. Потом то же со ссылками
/// вместо номеров, а если рядом с моделью лежит `.x`, плагин открывает его.
public class QuietOld : PEPluginClass
{
    public QuietOld() { m_option = new PEPluginOption(false, true, "Quiet old"); }

    static void Check(bool same, string what) { if (!same) throw new System.Exception("не сошлось: " + what); }
    static string Row(System.Collections.Generic.IEnumerable<int> list) { return string.Join(",", list); }

    static void Fresh(IPEBuilder make, IPEShortBuilder sc)
    {
        var m = make.CreateMaterial(); var b = make.CreateBone(); var k = make.CreateIK(); var y = make.CreateBody(); var j = make.CreateJoint();
        Check(m.Toon == -1 && m.Diffuse.W == 1f && m.Diffuse.X == 0f, "новый материал");
        Check(b.Parent == -1 && b.To == 0 && b.Kind == BoneKind.Rotate, "новая кость");
        Check(k.IK == -1 && k.Target == -1 && k.LimitOnce == 0.25f, "новая цепочка");
        Check(y.Mass == 1f && y.PositionDamping == 0.5f && y.RotationDamping == 0.5f && y.Friction == 0.5f && y.Restitution == 0f, "новое тело");
        Check(j.BodyA == -1 && j.BodyB == -1 && make.CreateExpression().Enable, "новая привязка");
        Check(sc.XBody().Mass == 1f && sc.XMaterial().Toon == -1 && sc.XIK().LimitOnce == 0.25f && sc.XBone().Parent == null, "новое со ссылками");
    }

    public override void Run(IPERunArgs args)
    {
        var host = args.Host;
        var link = host.Connector.Pmd;
        Fresh(host.Builder, host.Builder.SC);
        var pmd = link.GetCurrentState();
        Check(string.Join(",", pmd.Expression.Select(e => e.Name + e.Enable + e.Offsets.Count)) == "улыбкаTrue1,группаFalse0,удивлениеTrue0", "морфы");
        Check(Row(pmd.Material.Select(m => m.Toon)) == "-1,1,0" && pmd.ToonName[1] == "own.bmp" && pmd.ToonName[2] == "toon03.bmp", "тени");
        Check(Row(pmd.FrameExpression) == "0,-2,2", "рамка выражений " + Row(pmd.FrameExpression));
        Check(pmd.FrameBone.Count == 1 && Row(pmd.FrameBone[0].Bones) == "1,-2,2", "рамки");
        string kinds = string.Join(",", pmd.Bone.Select(b => b.Kind + ":" + b.To + ":" + b.IKParent));
        Check(kinds == "Rotate:0:0,Rotate:0:0,IK:0:0,IKTo:0:2,IKLink:3:2,RotateEffect:0:1,RotateRatio:0:50,Twist:0:0,RotateMove:0:0", "кости " + kinds);

        pmd.Bone[0].Name = "прежний вид";
        pmd.Bone[6].IKParent = 25;
        pmd.Bone[6].To = 3;
        pmd.Bone[5].IKParent = 2;
        pmd.Bone[4].To = 0;
        pmd.Bone[0].Kind = BoneKind.Twist;
        pmd.Bone[0].To = 1;
        pmd.Expression[1].Name = "другая";
        pmd.ToonName[1] = "new.bmp";
        pmd.FrameExpression.Insert(0, 1);
        pmd.FrameBone[0].Bones.Add(0);
        var morph = host.Builder.CreateExpression();
        morph.Name = "новый";
        pmd.Expression.Add(morph);
        link.Update(pmd);

        var pex = link.GetCurrentStateEx();
        pex.Bone[1].Name = "по ссылкам";
        link.UpdateEx(pex);

        string x = System.IO.Path.ChangeExtension(link.GetCurrentState().FilePath, ".x");
        if (!System.IO.File.Exists(x)) return;
        Check(host.Connector.Form.OpenPMXFile(x), "файл .x");
        pmd = link.GetCurrentState();
        pmd.Bone[0].Name = "после .x";
        link.Update(pmd);
    }
}

/// Веса и заголовок, которых библиотека в файл не пишет, и файлы, которые читает и пишет модель прежнего вида.
public class QuietFiles : PEPluginClass
{
    public QuietFiles() { m_option = new PEPluginOption(false, true, "Quiet files"); }

    static void Check(bool same, string what) { if (!same) throw new System.Exception("не сошлось: " + what); }

    /// PMX 1.0 с одной костью.
    static System.IO.Stream First(string name)
    {
        var stream = new System.IO.MemoryStream();
        var w = new System.IO.BinaryWriter(stream);
        w.Write(new byte[] { 0x50, 0x6D, 0x78, 0x20 }); w.Write(1f); w.Write(new byte[] { 5, 1, 1, 1, 1, 1 });
        w.Write(1f); for (int i = 0; i < 4; i++) w.Write(0);
        w.Write((byte)0); w.Write(0); w.Write(0); w.Write(0);
        var text = System.Text.Encoding.GetEncoding(932).GetBytes(name);
        w.Write(1); w.Write(text.Length); w.Write(text); w.Write(0); w.Write(new byte[] { 255, 0, 1, 0 }); w.Write(1f); w.Write(2f); w.Write(3f);
        for (int i = 0; i < 7; i++) w.Write(0);
        w.Flush();
        stream.Position = 0;
        return stream;
    }

    public override void Run(IPERunArgs args)
    {
        var link = args.Host.Connector;
        var pmx = link.Pmx.GetCurrentState();
        pmx.Header.Version = 2.1f;
        pmx.Header.UVACount = 2;
        for (int i = 0; i < 2; i++)
        {
            var v = pmx.Vertex[i];
            v.Bone1 = pmx.Bone[0]; v.Bone2 = pmx.Bone[1];
            v.Weight1 = v.Weight2 = i == 0 ? 1f : 0.2f;
        }
        link.Pmx.Update(pmx);
        Check(pmx.Vertex[0].Weight1 == 1f && pmx.Vertex[1].Weight2 == 0.2f && pmx.Header.Version == 2.1f && pmx.Header.UVACount == 2, "своя модель");

        var pmd = link.Pmd.GetCurrentState();
        int vertices = pmd.Vertex.Count, bones = pmd.Bone.Count;
        string file = System.IO.Path.Combine(System.IO.Path.GetTempPath(), "quiet-" + System.Diagnostics.Process.GetCurrentProcess().Id + ".dat");
        pmd.ToFile(file);
        Check(pmd.FilePath == file, "путь после записи");
        pmd.Clear();
        pmd.InitializeNormalPmd();
        pmd.ToFileEx(file);
        pmd.ToStreamEx(null);
        Check(pmd.Vertex.Count + pmd.Bone.Count + pmd.Face.Count == 0 && pmd.FilePath == "" && pmd.ToonName[1] == "toon02.bmp", "очистка");
        pmd.FromFile(file);
        Check(pmd.Vertex.Count == vertices && pmd.Bone.Count == bones && pmd.FilePath == "", "чтение PMD");
        string name = "очень длинное имя кости";
        pmd.FromStreamEx(First(name));
        Check(pmd.Bone.Count == 1 && pmd.Bone[0].Name == name && pmd.Bone[0].Position.Z == 3f, "поток PMX 1.0");
        using (var to = System.IO.File.Create(file)) First("б").CopyTo(to);
        pmd.FromFileEx(file);
        Check(pmd.Bone[0].Name == "б", "файл PMX 1.0");
        System.IO.File.Delete(file);

        pmd = link.Pmd.GetCurrentState();
        pmd.Header.ModelName = "прочитано";
        link.Pmd.Update(pmd);
    }
}

/// Окна прежнего вида: «Трансформации» со своими параметрами и «Проигрыватель движений» с событиями из двух кадров.
public class QuietWindows : PEPluginClass
{
    public QuietWindows() { m_option = new PEPluginOption(false, true, "Quiet windows"); }

    static void Check(bool same, string what) { if (!same) throw new System.Exception("не сошлось: " + what); }

    public override void Run(IPERunArgs args)
    {
        var view = args.Host.Connector.View;
        var pose = view.TransformView;
        Check(!pose.Visible, "спрятано");
        pose.Location = new Point(300, 200);
        pose.Size = new Size(900, 700);
        pose.Visible = true;
        Check(pose.Visible && pose.Location == new Point(300, 200) && pose.Size == new Size(900, 700), "место");
        Check(pose.WindowState == FormWindowState.Normal && pose.Focus(), "состояние");
        view.TransformViewSetting.Visible_Normal = true;
        Check(view.TransformViewSetting.Visible_Normal && !view.PmxViewSetting.Visible_Normal, "свои параметры");
        pose.SetBodyVisibles(pose.GetBodyVisibles());
        pose.SetJointVisibles(new bool[0]);
        pose.UpdateView();

        // «Дополнительное окно» и «Маскировка» — тоже настоящие, и настройки у добавочного вида свои.
        var sub = view.PmxViewHelper.SubView;
        sub.Visible = true;
        Check(sub.Visible, "дополнительное окно");
        var shown = sub.GetBodyVisibles();
        sub.SetBodyVisibles(shown);
        view.PMDViewHelper.SubViewSetting.AmbientColor = Color.Red;
        Check(view.PMDViewHelper.SubViewSetting.AmbientColor.ToArgb() == Color.Red.ToArgb(), "свет добавочного вида");
        Check(view.PmxViewSetting.AmbientColor.ToArgb() != Color.Red.ToArgb(), "свет 3D-окна");
        view.PmxViewSetting.AAType = PEPlugin.View.AntiAliasingType.x4;
        Check(view.PmxViewSetting.AAType == PEPlugin.View.AntiAliasingType.x4 && view.PmxViewSetting.ModelSize == 1f, "сглаживание");
        sub.Visible = false;
        var mask = view.PMDViewHelper.PartsSelect;
        mask.Location = new Point(40, 50);
        Check(!mask.Visible && mask.Location == new Point(40, 50), "маскировка");
        var form = args.Host.Connector.Form;
        form.SelectedTabPage = 4;
        Check(form.SelectedTabPage == 4 && form.GetBodyGroupColors()[3].G == 255 && form.GetBoneKindColors().Length == 10, "главное окно");

        var play = view.PmxView;
        Check(!play.IsVmdViewBootup && !play.EnableCameraVmdView, "проигрывателя нет");
        play.BootupVmdView(args.Host.Connector.Pmx.GetCurrentState(), null);
        play.ShowBoneVmdView = true;
        Check(play.IsVmdViewBootup && play.ShowBoneVmdView, "проигрыватель");
        play.SetVmeEvent(new Steps(), 5, 6);
        play.PlayVmdView();
        pose.Visible = false;
    }

    /// Первая кость едет вбок: 8, затем 9.
    class Steps : IPEVmeResult
    {
        class One : IPEVmeBoneResult, IPEVmeLightResult
        {
            public float X;
            public SlimDX.Vector3 T { get { return new SlimDX.Vector3(X, 0f, 0f); } }
            public SlimDX.Vector3 Translation { get { return T; } }
            public SlimDX.Quaternion R { get { return SlimDX.Quaternion.Identity; } }
            public SlimDX.Quaternion Rotation { get { return R; } }
            public SlimDX.Vector3 S { get { return new SlimDX.Vector3(1f, 1f, 1f); } }
            public SlimDX.Vector3 Scale { get { return S; } }
            public SlimDX.Vector3 C { get { return S; } }
            public SlimDX.Vector3 Color { get { return S; } }
            public SlimDX.Vector3 D { get { return new SlimDX.Vector3(0f, -1f, 0f); } }
            public SlimDX.Vector3 Direction { get { return D; } }
            public void Clear() { }
        }

        public int StartFrame { get { return 5; } }
        public int FrameCount { get { return 2; } }
        public bool EnableBone { get { return true; } }
        public bool EnableMorph { get { return false; } }
        public bool EnableCamera { get { return false; } }
        public bool EnableLight { get { return true; } }
        public int BoneCount { get { return 1; } }
        public int MorphCount { get { return -1; } }
        public string[] GetBoneNames() { return new[] { "" }; }
        public string[] GetMorphNames() { return null; }
        public IPEVmeBoneResult GetBoneResult(int frame, int bone) { return new One { X = frame + 3 }; }
        public IPEVmeBoneResult Bone(int frame, int bone) { return GetBoneResult(frame, bone); }
        public IPEVmeMorphResult GetMorphResult(int frame, int morph) { return null; }
        public IPEVmeMorphResult Morph(int frame, int morph) { return null; }
        public IPEVmeCameraResult GetCameraResult(int frame) { return null; }
        public IPEVmeCameraResult Camera(int frame) { return null; }
        public IPEVmeLightResult GetLightResult(int frame) { return new One(); }
        public IPEVmeLightResult Light(int frame) { return new One(); }
        public PEPlugin.Vmd.IPEVmd ToMotionVmd(bool skip = false) { return null; }
        public PEPlugin.Vmd.IPEVmd ToCameraVmd(bool skip = false, bool margin = false) { return null; }
        public PEPlugin.Vmd.IPEVmd ToLightVmd(bool skip = false) { return null; }
        public bool Preview(IPEPmd pmd, PEVmePreviewOption option = null) { return false; }
    }
}

/// Остальные части интерфейса: копия файла, вспомогательные окна, надпись, вложенные списки. Без единого окна.
public class QuietTools : PEPluginClass
{
    public QuietTools() { m_option = new PEPluginOption(false, true, "Quiet tools"); }

    static void Check(bool same, string what) { if (!same) throw new System.Exception("не сошлось: " + what); }

    public override void Run(IPERunArgs args)
    {
        var link = args.Host.Connector;
        var form = link.Form;
        var copy = System.IO.Path.Combine(System.IO.Path.GetTempPath(), "quiet-" + System.Diagnostics.Process.GetCurrentProcess().Id);
        form.SavePMXFile(copy + ".pmx");
        form.SavePMDFile(copy + ".pmd");
        var read = args.Host.Builder.CreatePmd(copy + ".pmd");
        Check(read.Vertex.Count == link.Pmx.GetCurrentState().Vertex.Count, "PMD с диска");
        foreach (var end in new[] { ".pmx", ".pmd" }) System.IO.File.Delete(copy + end);
        Check(form.IKItemsCount == 0 && form.SelectedIKLinkIndex == -1 && form.RedoCount == 0, "счёт");
        Check(link.System.FindRegisteredPluginsFromMenuText("нет такого") == null, "поиск без толку");
        // Признак «содержит» старый редактор понимал наоборот.
        Check(link.System.FindRegisteredPluginsFromMenuText("Quiet tools").Length == 1, "поиск плагина");
        Check(link.System.FindRegisteredPluginsFromMenuText("Quiet too") == null, "поиск по части подписи");
        Check(link.System.FindRegisteredPluginsFromMenuText("Quiet ", false).Length > 1, "поиск всех по части подписи");
        string place = link.Pmx.CurrentPath;
        link.Pmd.CurrentPath = place + ".pmx";
        Check(link.Pmx.CurrentPath == place + ".pmx", "путь модели");
        link.Pmx.CurrentPath = place;

        var pmx = args.Host.Builder.Pmx.Pmx();
        pmx.Clear();
        pmx.Material.Add(args.Host.Builder.Pmx.Material());
        using (var font = new Font("Arial", 18f)) pmx.Primitive.AddText(0, new V3(1f, 2f, 3f), font, "I", 0.01f, 0.5f, null);
        Check(pmx.Vertex.Count > 8 && pmx.Material[0].Faces.Count >= 12, "надпись");
        Check(pmx.Vertex.Max(v => v.Position.Z) == 3f && pmx.Vertex.Min(v => v.Position.Z) == 2.5f, "толщина надписи");

        var tools = link.View.PMDViewHelper;
        tools.PartsSelect.SetCheckedMaterialIndices(new[] { 1 });
        Check(string.Join(",", tools.PartsSelect.GetCheckedMaterialIndices()) == "1" && tools.PartsSelect.MaterialItemsCount == 2, "маскировка");
        tools.VertexEdit.MoveValue = PEStaticBuilder.SC.V3(1f, 2f, 3f);
        Check(tools.VertexEdit.MoveValue.Y == 2f, "объект");
        tools.VertexEdit.SetVertexMemory(0, new[] { 2, 3 });
        Check(tools.VertexEdit.GetVertexMemory(0).Length == 2, "память вершин");
        tools.VertexGuide.SetVertexIndices(new[] { 1, 2 });
        Check(tools.VertexGuide.GetVertexIndices().Length == 2, "помощник выбора");
        tools.WeightEdit.WeightValue = 40;
        Check(tools.WeightEdit.WeightValue == 40, "вес");

        link.View.PmxView.CameraPosition = new V3(0f, 10f, -40f);
        Check(System.Math.Abs(link.View.PmxView.CameraPosition.Z + 40f) < 0.01f, "камера");
        var target = link.View.PmxView.CameraTarget;
        link.View.PmxView.CameraRotateCenter = new V3(1f, 2f, 3f);
        Check(link.View.PmxView.CameraRotateCenter.Z == 3f && link.View.PmxView.CameraTarget.Z == target.Z, "центр вращения");
        form.InitializePMX();
        form.SelectedTabPage = 4;
    }
}

/// Движения VMD, события VME и вид модели со ссылками: что посчитано, сверяет сам, а записанное и показанное — проверка снаружи.
public class QuietMotion : PEPluginClass
{
    public QuietMotion() { m_option = new PEPluginOption(false, true, "Quiet motion"); }

    static void Check(bool same, string what) { if (!same) throw new System.Exception("не сошлось: " + what); }
    static bool Near(SlimDX.Vector3 a, float x, float y, float z, float how = 0.01f) { return (a - new SlimDX.Vector3(x, y, z)).Length() < how; }

    public override void Run(IPERunArgs args)
    {
        var host = args.Host;
        Check(host.Name == "PmxEditor_PluginHost" && host.Version == "1.0", "имя узла плагинов");
        Motion(host);
        Chain(host);
        Path(host);
        Linked(host);
        Events(host);
    }

    static void Motion(IPEPluginHost host)
    {
        var sc = host.Builder.SC;
        var pmx = host.Connector.Pmx.GetCurrentState();
        var vmd = sc.Vmd(pmx);
        Check(vmd.ModelName == "образец" && vmd.GetBoneIndex("голова") == 1 && vmd.GetBoneName(7) == null, "имена");
        var turn = new Q(0f, 90f, 0f);
        foreach (int frame in new[] { 10, 0, 20, 30, 40, 50 }) vmd.Bone.Add(sc.VmdBoneKey(frame, 1, new V3(System.Math.Min(frame, 20), 0f, 0f), frame == 0 ? new Q() : turn));
        vmd.Bone[2].IplX.X1 = 64; vmd.Bone[2].IplX.Y1 = 0;
        vmd.Bone[2].PhysicsOff = true;
        vmd.Morph.Add(sc.VmdMorphKey(5, 0, 0.5f));
        var camera = sc.VmdCameraKey();
        camera.FrameIndex = 3; camera.Distance = -20f; camera.FOV = 30; camera.IsPers = true; camera.IplD.Y2 = 99;
        vmd.Camera.Add(camera);
        vmd.Light.Add(sc.VmdLightKey());
        var shadow = sc.VmdSelfShadowKey();
        shadow.Mode = 2; shadow.Distance = 0.25f;
        vmd.SelfShadow.Add(shadow);
        string path = host.Connector.Pmx.CurrentPath + ".vmd";
        vmd.ToFile(path);
        // Кадр 40 такой же, как соседи, и лишний.
        var read = sc.Vmd(new[] { "голова" }, new string[0]);
        read.FromFile(path);
        Check(read.Bone.Count == 5 && read.FilePath == path && read.Bone[0].FrameIndex == 0 && read.GetMorphIndex("улыбка") == 0, "чтение");
        Check(read.Bone[2].PhysicsOff && !read.Bone[1].PhysicsOff && read.Bone[2].IplX.X1 == 64 && read.Bone[2].IplX.Y2 == 107, "кривая и физика");
        Check(read.Camera[0].FOV == 30 && read.Camera[0].IsPers && read.Camera[0].IplD.Y2 == 99 && read.SelfShadow[0].Distance == 0.25f, "камера и тень");
        read.Bone.Add(sc.VmdBoneKey(10, 0, new V3(7f, 0f, 0f), new Q()));
        read.NormalizeKeys();
        Check(read.Bone.Count == 5 && read.Bone[1].Translation.X == 7f, "повтор кадра");
        var copy = (PEPlugin.Vmd.IPEVmd)vmd.Clone();
        copy.Bone[0].Translation.X = 99f;
        Check(vmd.Bone[0].Translation.X != 99f && copy.GetBoneNames().Length == 2, "копия");
        var pose = sc.VmdBonePoseState(vmd, 1);
        Check(Near(pose.GetPose(5).T, 5f, 0f, 0f) && System.Math.Abs(pose.GetPose(5).R.Y - 0.3827f) < 0.001f && pose.ToPoseArray().Length == 51, "поза между ключами");
        Check(pose.ToBoneKeyArray(0, 100)[1].FrameIndex == 101 && sc.VmdBonePoseState(vmd, 0, 1).Length == 2, "позы ключами");

        // То же движение событиями: прямая кривая и гнутая.
        var pmd = host.Connector.Pmd.GetCurrentState();
        // Сдвиг движение даёт только тем костям, которые умеют двигаться.
        pmd.Bone[1].Kind = BoneKind.RotateMove;
        var vme = sc.Vme(pmd);
        vme.SetVmd(vmd);
        var result = vme.Run();
        Check(result.FrameCount == 51 && Near(result.Bone(5, 1).T, 5f, 0f, 0f) && result.Bone(15, 1).T.X < 14f && result.Bone(10, 1).R.Y > 0.7f, "движение событиями");
        Check(result.Morph(5, 0).V == 0.5f && System.Math.Abs(result.Morph(4, 0).V - 0.4f) < 0.001f, "морф событиями");
        Check(result.EnableCamera && result.Camera(3).FOV == 30f && Near(result.Camera(3).Pos, 0f, 0f, -20f), "камера событиями");
        var back = result.ToCameraVmd();
        Check(back.Camera.Count == 51 && Near(new V3(back.Camera[3].Angle), 0f, 0f, 0f) && back.Camera[3].Distance == -20f, "камера обратно");
        Check(result.ToCameraVmd(false, true).Camera.Count == 26, "ключи через кадр");
    }

    static void Chain(IPEPluginHost host)
    {
        var build = host.Builder.Pmx;
        var pmx = build.Pmx();
        pmx.Clear();
        for (int i = 0; i < 5; i++) { var b = build.Bone(); b.Name = "к" + i; pmx.Bone.Add(b); }
        pmx.Bone[0].Position = new V3(0f, 10f, 0f);
        pmx.Bone[1].Position = new V3(0f, 5f, -0.5f); pmx.Bone[1].Parent = pmx.Bone[0];
        pmx.Bone[2].Position = new V3(0f, 0f, 0f); pmx.Bone[2].Parent = pmx.Bone[1];
        pmx.Bone[3].IsIK = true;
        pmx.Bone[3].IK.Target = pmx.Bone[2]; pmx.Bone[3].IK.LoopCount = 40; pmx.Bone[3].IK.Angle = 2f;
        pmx.Bone[3].IK.Links.Add(build.IKLink(pmx.Bone[1]));
        pmx.Bone[3].IK.Links.Add(build.IKLink(pmx.Bone[0]));
        pmx.Bone[3].IK.Links[0].IsLimit = true;
        pmx.Bone[3].IK.Links[0].Low = new V3(-3.1f, 0f, 0f);
        pmx.Bone[3].IK.Links[0].High = new V3(-0.01f, 0f, 0f);
        pmx.Bone[4].Position = new V3(9f, 0f, 0f);
        pmx.Bone[4].IsAppendTranslation = true; pmx.Bone[4].AppendParent = pmx.Bone[3]; pmx.Bone[4].AppendRatio = 0.5f;
        var vme = host.Builder.SC.Vme();
        vme.InitFromPmx(pmx);
        vme.Bone[3].P.Set(0, new SlimDX.Vector3(0f, 4f, 0f));
        vme.Run();
        Check(Near(vme.Bone[2].BS.P.Get(), 0f, 4f, 0f, 0.05f), "IK: " + vme.Bone[2].BS.P.Get());
        Check(Near(vme.Bone[4].BS.P.Get(), 9f, 2f, 0f), "придаток");
        Check(vme.Bone[1].IsTransformed, "связанная кость");
    }

    static void Path(IPEPluginHost host)
    {
        var path = host.Builder.SC.VmePath();
        path.SetPoint(new[] { new SlimDX.Vector3(0f, 0f, 0f), new SlimDX.Vector3(4f, 0f, 0f), new SlimDX.Vector3(4f, 4f, 0f) });
        Check(path.RangeMax == 8.0 && path.GetDistanceAtPoint(1) == 4.0 && path.GetDistanceAtPoint(3) == -1.0, "длина пути");
        Check(Near(path.GetPathPoint(4.0), 4f, 0f, 0f) && Near(path.GetPathPoint(2.0), 2.375f, -0.375f, 0f), "гладкий путь: " + path.GetPathPoint(2.0));
        path.PathType = PEVmePathType.Linear;
        Check(Near(path.GetPathPoint(6.0), 4f, 2f, 0f) && path.GetPathPoints(2.0).Length == 5, "ломаная");
        Check(path.CreateFrontDirections(path.GetPathPoints(2.0), 1).Length == 5, "направления");
        path.Clear();
        path.AddPoint(new SlimDX.Vector3(1f, 1f, 1f));
        Check(Near(path.GetPathPoint(3.0), 1f, 1f, 1f), "одна точка");
    }

    static void Linked(IPEPluginHost host)
    {
        var link = host.Connector.Pmd;
        var pex = link.GetCurrentStateEx();
        Check(pex.Bone[1].Parent == pex.Bone[0] && pex.Body[1].Bone == pex.Bone[1] && pex.Joint[0].BodyB == pex.Body[1], "ссылки");
        Check(pex.Material[1].Faces.Count == 1 && pex.Material[1].Faces[0].Vertex3 == pex.Vertex[3], "грани по ссылкам");
        Check(((IPEXBone)pex.Bone[1].Clone()).Parent == pex.Bone[0], "копия кости");
        var bone = host.Builder.SC.XBone();
        bone.Name = "первая"; bone.Kind = BoneKind.RotateMove; bone.Position = new V3(1f, 2f, 3f);
        // Номера сдвигаются, а ссылки остаются верными.
        pex.Bone.Insert(0, bone);
        pex.Primitive.AddBox(0, new V3(0f, 20f, 0f), 2f, 2f, 2f, bone);
        pex.Material[0].Name = "с коробкой";
        link.UpdateEx(pex);
    }

    static void Events(IPEPluginHost host)
    {
        var vme = host.Builder.SC.Vme(host.Connector.Pmd.GetCurrentState());
        IPEVmeBone root = vme.Bone[1], head = vme.Bone[2];
        Check(vme.EnablePmd && head.Name == "голова" && Near(head.InitialPosition, 0f, 8f, 0f), "кости");
        root.P.MoveTo(0, 4, new SlimDX.Vector3(8f, 0f, 0f));
        root.S.Set(0, 9, new SlimDX.Vector3(2f, 2f, 2f));
        // Голова стоит на месте, пока центр едет, но очередь у неё поздняя.
        head.P.Set(0, 9, new SlimDX.Vector3(0f, 8f, 0f), OpType.Set, 1);
        int seen = 0;
        vme.GroupBone.SetEvent(2, state => seen++);
        vme.Morph[0].V.SetV(0, 0.1f);
        var result = vme.Run();
        Check(result.FrameCount == 10 && seen == 3 && result.Bone(10, 1) == null, "счёт кадров");
        Check(Near(result.Bone(2, 1).T, 4f, 0f, 0f) && Near(result.Bone(9, 1).T, 8f, 0f, 0f), "езда: " + result.Bone(2, 1).T);
        Check(Near(result.Bone(4, 2).T, -4f, -4f, 0f), "место головы: " + result.Bone(4, 2).T);
        Check(System.Math.Abs(result.Morph(5, 0).V - 0.5f) < 0.001f && !result.EnableCamera && !result.EnableLight, "морф");
        Check(result.ToMotionVmd().Bone.Count == 30, "в движение");
        bool refused = false;
        try { vme.AddBone("лишняя", new SlimDX.Vector3()); } catch (System.Exception) { refused = true; }
        Check(refused, "кость к готовой модели");
        Check(vme.Preview(new PEVmePreviewOption(0, 9, true)), "просмотр");
    }
}
