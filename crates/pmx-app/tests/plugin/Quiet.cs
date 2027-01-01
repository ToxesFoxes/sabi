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
        form.InitializePMX();
        form.SelectedTabPage = 4;
    }
}
