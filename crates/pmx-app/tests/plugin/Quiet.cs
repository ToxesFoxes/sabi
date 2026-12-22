// Пробные плагины для проверки моста: без единого окна.
using System.Linq;
using PEPlugin;
using PEPlugin.Pmd;
using PEPlugin.Pmx;
using PEPlugin.SDX;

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
