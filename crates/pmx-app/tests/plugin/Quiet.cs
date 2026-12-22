// Пробные плагины для проверки моста: без единого окна.
using System.Drawing;
using System.Linq;
using System.Windows.Forms;
using PEPlugin;
using PEPlugin.Pmd;
using PEPlugin.Pmx;
using PEPlugin.SDX;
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
