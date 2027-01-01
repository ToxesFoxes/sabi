// События движения (VME) для плагинов: плагин назначает их кадрам, а здесь они
// по кадрам выполняются, и получаются позы костей, морфы, камера и свет.
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows.Forms;
using PEPlugin.Pmd;
using PEPlugin.Pmx;
using PEPlugin.SDX;
using PEPlugin.View;
using PEPlugin.Vmd;
using PEPlugin.Vme;
using SlimDX;

static class Op
{
    public static Vector3 Times(Vector3 a, Vector3 b) { return new Vector3(a.X * b.X, a.Y * b.Y, a.Z * b.Z); }
    public static float Do(float now, float v, OpType op) { return op == OpType.Set ? v : op == OpType.Add ? now + v : now * v; }
    public static Vector3 Do(Vector3 now, Vector3 v, OpType op) { return op == OpType.Set ? v : op == OpType.Add ? now + v : Times(now, v); }
    public static Quaternion Do(Quaternion now, Quaternion v, OpType op) { return op == OpType.Set ? v : op == OpType.Add ? now + v : now * v; }
    public static Matrix Do(Matrix now, Matrix v, OpType op) { return op == OpType.Set ? v : op == OpType.Add ? now + v : now * v; }
    /// Вектор меняет в матрице только сдвиг.
    public static Matrix Shift(Matrix now, Vector3 v, OpType op)
    {
        M.SetTrans(ref now, Do(new Vector3(now.M41, now.M42, now.M43), v, op));
        return now;
    }
}

/// Число: само значение, его скорость и ускорение за кадр.
class Number : IPEVmeSingleValue
{
    public float PV { get; set; }
    public float V { get; set; }
    public float A { get; set; }
    public float PrimaryValue { get { return PV; } set { PV = value; } }
    public float Velocity { get { return V; } set { V = value; } }
    public float Acceleration { get { return A; } set { A = value; } }

    public object Clone() { return MemberwiseClone(); }
    public void Clear() { PV = V = A = 0f; }
    public void ClearV() { V = 0f; }
    public void ClearA() { A = 0f; }
    public void Update() { V += A; PV += V; }
    public float Get() { return PV; }
    public void Set(float v, OpType op = OpType.Set) { PV = Op.Do(PV, v, op); }
    public float GetV() { return V; }
    public void SetV(float v, OpType op = OpType.Set) { V = Op.Do(V, v, op); }
    public float GetA() { return A; }
    public void SetA(float v, OpType op = OpType.Set) { A = Op.Do(A, v, op); }
}

class Turning : IPEVmeQuaternionValue
{
    public Quaternion PV { get; set; }
    public Quaternion V { get; set; }
    public Quaternion A { get; set; }
    public Quaternion PrimaryValue { get { return PV; } set { PV = value; } }
    public Quaternion Velocity { get { return V; } set { V = value; } }
    public Quaternion Acceleration { get { return A; } set { A = value; } }

    public Turning() { Clear(); }
    public object Clone() { return MemberwiseClone(); }
    public void Clear() { PV = V = A = Quaternion.Identity; }
    public void ClearV() { V = Quaternion.Identity; }
    public void ClearA() { A = Quaternion.Identity; }
    public void Update() { V *= A; PV *= V; }
    public Quaternion Get() { return PV; }
    public void Set(Quaternion q, OpType op = OpType.Set) { PV = Op.Do(PV, q, op); }
    public Quaternion GetV() { return V; }
    public void SetV(Quaternion q, OpType op = OpType.Set) { V = Op.Do(V, q, op); }
    public Quaternion GetA() { return A; }
    public void SetA(Quaternion q, OpType op = OpType.Set) { A = Op.Do(A, q, op); }
}

class Moving : IPEVmeVectorValue
{
    public Vector3 PV { get; set; }
    public Matrix V { get; set; }
    public Matrix A { get; set; }
    public Vector3 PrimaryValue { get { return PV; } set { PV = value; } }
    public Matrix Velocity { get { return V; } set { V = value; } }
    public Matrix Acceleration { get { return A; } set { A = value; } }

    public Moving() { Clear(); }
    public object Clone() { return MemberwiseClone(); }
    public virtual void Clear() { PV = Vector3.Zero; V = A = Matrix.Identity; }
    public void ClearV() { V = Matrix.Identity; }
    public void ClearA() { A = Matrix.Identity; }
    public void Update() { V *= A; PV = Vector3.TransformCoordinate(PV, V); }
    public Vector3 Get() { return PV; }
    public void Set(Vector3 v, OpType op = OpType.Set) { PV = Op.Do(PV, v, op); }
    public Matrix GetV() { return V; }
    public void SetV(Vector3 v, OpType op = OpType.Set) { V = Op.Shift(V, v, op); }
    public void SetV(Matrix m, OpType op = OpType.Set) { V = Op.Do(V, m, op); }
    public Matrix GetA() { return A; }
    public void SetA(Vector3 v, OpType op = OpType.Set) { A = Op.Shift(A, v, op); }
    public void SetA(Matrix m, OpType op = OpType.Set) { A = Op.Do(A, m, op); }
}

/// Масштаб кости: свой и общий, с учётом родителей.
class Scaling : Moving, IPEVmeScale
{
    public Func<Limb> Limb = () => null;

    public override void Clear() { base.Clear(); PV = new Vector3(1f, 1f, 1f); }
    public Vector3 GlobalScale { get { return GS; } set { GS = value; } }
    public Vector3 GetGS() { return GS; }
    public void SetGS(Vector3 v, OpType op = OpType.Set) { GS = Op.Do(GS, v, op); }

    public Vector3 GS
    {
        get { var limb = Limb(); return limb == null ? PV : M.SubScale(ref limb.World); }
        set
        {
            var limb = Limb();
            if (limb == null) { PV = value; return; }
            var whole = limb.Parent == null ? new Vector3(1f, 1f, 1f) : M.SubScale(ref limb.Parent.World);
            PV = new Vector3(whole.X == 0f ? 1f : value.X / whole.X, whole.Y == 0f ? 1f : value.Y / whole.Y, whole.Z == 0f ? 1f : value.Z / whole.Z);
        }
    }
}

/// Место: сдвиг, посчитанный от исходного положения.
class Place : IPEVmePosition
{
    public readonly IPEVmeVectorValue Shift;
    /// Кость, связанная с другими, с готовой позой всей модели; у отдельной её нет.
    public Func<Limb> Limb = () => null;
    public Vector3 IP { get; set; }

    public Place(IPEVmeVectorValue shift) { Shift = shift; }
    public Vector3 InitialPosition { get { return IP; } }
    public Vector3 GetIP() { return IP; }
    public Vector3 Position { get { return P; } set { P = value; } }
    public Vector3 PV { get { return P; } set { P = value; } }
    public Vector3 PrimaryValue { get { return P; } set { P = value; } }
    public object Clone() { return new Place(Shift) { IP = IP, Limb = Limb }; }
    public void Clear() { P = IP; }
    public Vector3 Get() { return P; }
    public void Set(Vector3 p, OpType op = OpType.Set) { P = op == OpType.Set ? p : Op.Do(P, p, op); }

    public Vector3 P
    {
        get { var limb = Limb(); return limb == null ? Shift.PV + IP : limb.Place; }
        set
        {
            var limb = Limb();
            if (limb == null) { Shift.PV = value - IP; return; }
            if (limb.Parent != null) value = Vector3.TransformCoordinate(value, Matrix.Invert(limb.Parent.World));
            Shift.PV = value - limb.Offset;
        }
    }
}

/// Направление: поворот с учётом родителей.
class Heading : IPEVmeDirection
{
    readonly IPEVmeQuaternionValue turn;
    public Func<Limb> Limb = () => null;

    public Heading(IPEVmeQuaternionValue turn) { this.turn = turn; }
    public Quaternion Direction { get { return D; } set { D = value; } }
    public Quaternion PV { get { return D; } set { D = value; } }
    public Quaternion PrimaryValue { get { return D; } set { D = value; } }
    public object Clone() { return new Heading(turn) { Limb = Limb }; }
    public void Clear() { D = Quaternion.Identity; }
    public Quaternion Get() { return D; }
    public void Set(Quaternion q, OpType op = OpType.Set) { D = op == OpType.Set ? q : Op.Do(D, q, op); }

    public Quaternion D
    {
        get { var limb = Limb(); return limb == null ? turn.PV : Quaternion.RotationMatrix(M.SubRotate(ref limb.World)); }
        set
        {
            var limb = Limb();
            if (limb != null && limb.Parent != null) value = Quaternion.RotationMatrix(Matrix.RotationQuaternion(value) * Matrix.Invert(M.SubRotate(ref limb.Parent.World)));
            turn.PV = value;
        }
    }
}

abstract class Stage : IPEVmeEventState
{
    public int StartFrame { get; set; }
    public int Frame { get; set; }
    public IPEVmeObject Extern { get; set; }
    public abstract void Clear();
    public abstract void Update();
    public abstract object Clone();

    protected T Same<T>(T next) where T : Stage { next.StartFrame = StartFrame; next.Frame = Frame; next.Extern = Extern; return next; }
}

class BoneStage : Stage, IPEVmeBoneState
{
    public readonly Moving Move;
    public readonly Turning Turn;
    public readonly Scaling Size;
    public readonly Place Spot;
    public readonly Heading Way;

    public BoneStage() : this(new Moving(), new Turning(), new Scaling()) { }
    BoneStage(Moving move, Turning turn, Scaling size) { Move = move; Turn = turn; Size = size; Spot = new Place(move); Way = new Heading(turn); }

    public IPEVmeVectorValue T { get { return Move; } }
    public IPEVmeVectorValue Translation { get { return Move; } }
    public IPEVmeQuaternionValue R { get { return Turn; } }
    public IPEVmeQuaternionValue Rotation { get { return Turn; } }
    public IPEVmePosition P { get { return Spot; } }
    public IPEVmePosition Position { get { return Spot; } }
    public IPEVmeDirection D { get { return Way; } }
    public IPEVmeDirection Direction { get { return Way; } }
    public IPEVmeScale S { get { return Size; } }
    public IPEVmeScale Scale { get { return Size; } }
    public override void Clear() { Move.Clear(); Turn.Clear(); Size.Clear(); }
    public override void Update() { Move.Update(); Turn.Update(); Size.Update(); }
    public override object Clone()
    {
        var next = Same(new BoneStage((Moving)Move.Clone(), (Turning)Turn.Clone(), (Scaling)Size.Clone()));
        next.Spot.IP = Spot.IP;
        return next;
    }
}

class NumberStage : Stage, IPEVmeSingleValueState
{
    Number number = new Number();
    public IPEVmeSingleValue V { get { return number; } }
    public IPEVmeSingleValue Value { get { return number; } }
    public override void Clear() { number.Clear(); }
    public override void Update() { number.Update(); }
    public override object Clone() { return Same(new NumberStage { number = (Number)number.Clone() }); }
}

class CameraStage : Stage, IPEVmeCameraState
{
    readonly Moving move;
    public readonly Place Spot;
    public CameraStage() : this(new Moving()) { }
    CameraStage(Moving move) { this.move = move; Spot = new Place(move); }
    public IPEVmeVectorValue T { get { return move; } }
    public IPEVmeVectorValue Translation { get { return move; } }
    public IPEVmePosition P { get { return Spot; } }
    public IPEVmePosition Position { get { return Spot; } }
    public override void Clear() { move.Clear(); }
    public override void Update() { move.Update(); }
    public override object Clone() { var next = Same(new CameraStage((Moving)move.Clone())); next.Spot.IP = Spot.IP; return next; }
}

class LightStage : Stage, IPEVmeLightState
{
    Moving color = new Moving(), way = new Moving();
    public IPEVmeVectorValue C { get { return color; } }
    public IPEVmeVectorValue Color { get { return color; } }
    public IPEVmeVectorValue D { get { return way; } }
    public IPEVmeVectorValue Direction { get { return way; } }
    public override void Clear() { color.Clear(); way.Clear(); }
    public override void Update() { color.Update(); way.Update(); }
    public override object Clone() { return Same(new LightStage { color = (Moving)color.Clone(), way = (Moving)way.Clone() }); }
}

/// События одного участника: кадр, очередь и само действие.
abstract class Actor : IPEVmeEventElement
{
    class One { public int Frame, Id; public PEVmeEvent Event; }

    List<One> events = new List<One>();
    public readonly Stage State;
    public IPEVmeObject Extern { get; private set; }
    public bool Enable { get; set; }
    public string Name { get; set; }
    public bool IsRunning { get; private set; }
    public int LastFrame { get; private set; }
    public int EventCount { get { return events.Count; } }
    public HashSet<int> Ids { get; private set; }

    protected Actor(IPEVmeObject owner, Stage state)
    {
        Extern = state.Extern = owner;
        State = state;
        Enable = true;
        Ids = new HashSet<int>();
    }

    public void ClearEvents() { events.Clear(); Ids.Clear(); LastFrame = 0; }
    public void SetEvent(int frame, PEVmeEvent ev, int id = 0)
    {
        events.Add(new One { Frame = frame, Id = id, Event = ev });
        LastFrame = Math.Max(LastFrame, frame);
        Ids.Add(id);
    }
    public void SetEvent(int frame, Action ev, int id = 0) { SetEvent(frame, s => ev(), id); }
    public void SetEvent(int frameSt, int frameEd, PEVmeEvent ev, int id = 0) { for (int i = frameSt; i <= frameEd; i++) SetEvent(i, ev, id); }
    public void SetEvent(int frameSt, int frameEd, Action ev, int id = 0) { SetEvent(frameSt, frameEd, s => ev(), id); }
    public PEVmeEvent[] GetEvents(int frame, int id = 0) { return events.Where(e => e.Frame == frame && e.Id == id).Select(e => e.Event).ToArray(); }

    void Remove(Predicate<One> which) { events.RemoveAll(which); Ids = new HashSet<int>(events.Select(e => e.Id)); }
    public void RemoveEvent(PEVmeEvent ev) { Remove(e => e.Event == ev); }
    public void RemoveEvent(int frame, int id = 0) { Remove(e => e.Frame == frame && e.Id == id); }

    public void RunEvent(int frame, int id = 0)
    {
        IsRunning = true;
        try { foreach (var ev in events.Where(e => e.Frame == frame && e.Id == id).ToList()) ev.Event(State); }
        finally { IsRunning = false; }
    }

    Dictionary<int, List<One>> line;

    /// Разложить события по кадрам и вернуть всё к началу.
    public void Begin(int frame)
    {
        line = events.GroupBy(e => e.Frame).ToDictionary(g => g.Key, g => g.ToList());
        State.Clear();
        State.StartFrame = State.Frame = frame;
    }

    public void Step(int frame, int id)
    {
        List<One> now;
        if (!Enable || !line.TryGetValue(frame, out now)) return;
        IsRunning = true;
        try { foreach (var ev in now) if (ev.Id == id) ev.Event(State); }
        finally { IsRunning = false; }
    }

    public void Next() { State.Update(); State.Frame++; }
}

/// Назначение событий значению: одному кадру или каждому из ряда.
abstract class Assign<S>
{
    protected readonly IPEVmeFrameEvent On;
    readonly Func<IPEVmeEventState, S> part;
    protected Assign(IPEVmeFrameEvent on, Func<IPEVmeEventState, S> part) { On = on; this.part = part; }
    protected void Do(int from, int to, Action<S, IPEVmeEventState> act, int id)
    {
        On.SetEvent(from, to, (PEVmeEvent)(s => act(part(s), s)), id);
    }
}

class NumberAssign : Assign<IPEVmeSingleValue>, IPEVmeSingleValueEventOperator
{
    public NumberAssign(IPEVmeFrameEvent on, Func<IPEVmeEventState, IPEVmeSingleValue> part) : base(on, part) { }
    public void SetZero(int frame, int id = 0) { Set(frame, 0f, OpType.Set, id); }
    public void SetZeroV(int frame, int id = 0) { SetV(frame, 0f, OpType.Set, id); }
    public void SetZeroA(int frame, int id = 0) { SetA(frame, 0f, OpType.Set, id); }
    public void Set(int frame, float off, OpType op = OpType.Set, int id = 0) { Set(frame, frame, off, op, id); }
    public void Set(int frame, StateValueProc proc, OpType op = OpType.Set, int id = 0) { Set(frame, frame, proc, op, id); }
    public void SetV(int frame, float v, OpType op = OpType.Set, int id = 0) { SetV(frame, frame, v, op, id); }
    public void SetV(int frame, StateValueProc proc, OpType op = OpType.Set, int id = 0) { SetV(frame, frame, proc, op, id); }
    public void SetA(int frame, float a, OpType op = OpType.Set, int id = 0) { SetA(frame, frame, a, op, id); }
    public void SetA(int frame, StateValueProc proc, OpType op = OpType.Set, int id = 0) { SetA(frame, frame, proc, op, id); }
    public void Set(int frameSt, int frameEd, float off, OpType op = OpType.Set, int id = 0) { Do(frameSt, frameEd, (v, s) => v.Set(off, op), id); }
    public void Set(int frameSt, int frameEd, StateValueProc proc, OpType op = OpType.Set, int id = 0) { Do(frameSt, frameEd, (v, s) => v.Set(proc(s), op), id); }
    public void SetV(int frameSt, int frameEd, float n, OpType op = OpType.Set, int id = 0) { Do(frameSt, frameEd, (v, s) => v.SetV(n, op), id); }
    public void SetV(int frameSt, int frameEd, StateValueProc proc, OpType op = OpType.Set, int id = 0) { Do(frameSt, frameEd, (v, s) => v.SetV(proc(s), op), id); }
    public void SetA(int frameSt, int frameEd, float a, OpType op = OpType.Set, int id = 0) { Do(frameSt, frameEd, (v, s) => v.SetA(a, op), id); }
    public void SetA(int frameSt, int frameEd, StateValueProc proc, OpType op = OpType.Set, int id = 0) { Do(frameSt, frameEd, (v, s) => v.SetA(proc(s), op), id); }
}

class TurnAssign : Assign<IPEVmeQuaternionValue>, IPEVmeQuaternionValueEventOperator
{
    public TurnAssign(IPEVmeFrameEvent on, Func<IPEVmeEventState, IPEVmeQuaternionValue> part) : base(on, part) { }
    public void SetZero(int frame, int id = 0) { Set(frame, Quaternion.Identity, OpType.Set, id); }
    public void SetZeroV(int frame, int id = 0) { SetV(frame, Quaternion.Identity, OpType.Set, id); }
    public void SetZeroA(int frame, int id = 0) { SetA(frame, Quaternion.Identity, OpType.Set, id); }
    public void Set(int frame, Quaternion q, OpType op = OpType.Set, int id = 0) { Set(frame, frame, q, op, id); }
    public void Set(int frame, StateQuaternionProc proc, OpType op = OpType.Set, int id = 0) { Set(frame, frame, proc, op, id); }
    public void SetV(int frame, Quaternion q, OpType op = OpType.Set, int id = 0) { SetV(frame, frame, q, op, id); }
    public void SetV(int frame, StateQuaternionProc proc, OpType op = OpType.Set, int id = 0) { SetV(frame, frame, proc, op, id); }
    public void SetA(int frame, Quaternion q, OpType op = OpType.Set, int id = 0) { SetA(frame, frame, q, op, id); }
    public void SetA(int frame, StateQuaternionProc proc, OpType op = OpType.Set, int id = 0) { SetA(frame, frame, proc, op, id); }
    public void Set(int frameSt, int frameEd, Quaternion q, OpType op = OpType.Set, int id = 0) { Do(frameSt, frameEd, (v, s) => v.Set(q, op), id); }
    public void Set(int frameSt, int frameEd, StateQuaternionProc proc, OpType op = OpType.Set, int id = 0) { Do(frameSt, frameEd, (v, s) => v.Set(proc(s), op), id); }
    public void SetV(int frameSt, int frameEd, Quaternion q, OpType op = OpType.Set, int id = 0) { Do(frameSt, frameEd, (v, s) => v.SetV(q, op), id); }
    public void SetV(int frameSt, int frameEd, StateQuaternionProc proc, OpType op = OpType.Set, int id = 0) { Do(frameSt, frameEd, (v, s) => v.SetV(proc(s), op), id); }
    public void SetA(int frameSt, int frameEd, Quaternion q, OpType op = OpType.Set, int id = 0) { Do(frameSt, frameEd, (v, s) => v.SetA(q, op), id); }
    public void SetA(int frameSt, int frameEd, StateQuaternionProc proc, OpType op = OpType.Set, int id = 0) { Do(frameSt, frameEd, (v, s) => v.SetA(proc(s), op), id); }
}

class MoveAssign : Assign<IPEVmeVectorValue>, IPEVmeScalingEventOperator
{
    public MoveAssign(IPEVmeFrameEvent on, Func<IPEVmeEventState, IPEVmeVectorValue> part) : base(on, part) { }
    public void SetZero(int frame, int id = 0) { Set(frame, Vector3.Zero, OpType.Set, id); }
    public void SetZeroV(int frame, int id = 0) { SetV(frame, Matrix.Identity, OpType.Set, id); }
    public void SetZeroA(int frame, int id = 0) { SetA(frame, Matrix.Identity, OpType.Set, id); }
    public void Set(int frame, Vector3 val, OpType op = OpType.Set, int id = 0) { Set(frame, frame, val, op, id); }
    public void Set(int frame, StateVectorProc proc, OpType op = OpType.Set, int id = 0) { Set(frame, frame, proc, op, id); }
    public void SetV(int frame, Vector3 v, OpType op = OpType.Set, int id = 0) { SetV(frame, frame, v, op, id); }
    public void SetV(int frame, StateVectorProc proc, OpType op = OpType.Set, int id = 0) { SetV(frame, frame, proc, op, id); }
    public void SetV(int frame, Matrix m, OpType op = OpType.Set, int id = 0) { SetV(frame, frame, m, op, id); }
    public void SetV(int frame, StateMatrixProc proc, OpType op = OpType.Set, int id = 0) { SetV(frame, frame, proc, op, id); }
    public void SetA(int frame, Vector3 a, OpType op = OpType.Set, int id = 0) { SetA(frame, frame, a, op, id); }
    public void SetA(int frame, StateVectorProc proc, OpType op = OpType.Set, int id = 0) { SetA(frame, frame, proc, op, id); }
    public void SetA(int frame, Matrix m, OpType op = OpType.Set, int id = 0) { SetA(frame, frame, m, op, id); }
    public void SetA(int frame, StateMatrixProc proc, OpType op = OpType.Set, int id = 0) { SetA(frame, frame, proc, op, id); }
    public void Set(int frameSt, int frameEd, Vector3 trans, OpType op = OpType.Set, int id = 0) { Do(frameSt, frameEd, (v, s) => v.Set(trans, op), id); }
    public void Set(int frameSt, int frameEd, StateVectorProc proc, OpType op = OpType.Set, int id = 0) { Do(frameSt, frameEd, (v, s) => v.Set(proc(s), op), id); }
    public void SetV(int frameSt, int frameEd, Vector3 to, OpType op = OpType.Set, int id = 0) { Do(frameSt, frameEd, (v, s) => v.SetV(to, op), id); }
    public void SetV(int frameSt, int frameEd, StateVectorProc proc, OpType op = OpType.Set, int id = 0) { Do(frameSt, frameEd, (v, s) => v.SetV(proc(s), op), id); }
    public void SetV(int frameSt, int frameEd, Matrix m, OpType op = OpType.Set, int id = 0) { Do(frameSt, frameEd, (v, s) => v.SetV(m, op), id); }
    public void SetV(int frameSt, int frameEd, StateMatrixProc proc, OpType op = OpType.Set, int id = 0) { Do(frameSt, frameEd, (v, s) => v.SetV(proc(s), op), id); }
    public void SetA(int frameSt, int frameEd, Vector3 a, OpType op = OpType.Set, int id = 0) { Do(frameSt, frameEd, (v, s) => v.SetA(a, op), id); }
    public void SetA(int frameSt, int frameEd, StateVectorProc proc, OpType op = OpType.Set, int id = 0) { Do(frameSt, frameEd, (v, s) => v.SetA(proc(s), op), id); }
    public void SetA(int frameSt, int frameEd, Matrix m, OpType op = OpType.Set, int id = 0) { Do(frameSt, frameEd, (v, s) => v.SetA(m, op), id); }
    public void SetA(int frameSt, int frameEd, StateMatrixProc proc, OpType op = OpType.Set, int id = 0) { Do(frameSt, frameEd, (v, s) => v.SetA(proc(s), op), id); }
    public void SetGS(int frame, Vector3 scale, OpType op = OpType.Set, int id = 0) { SetGS(frame, frame, scale, op, id); }
    public void SetGS(int frame, StateVectorProc proc, OpType op = OpType.Set, int id = 0) { SetGS(frame, frame, proc, op, id); }
    public void SetGS(int frameSt, int frameEd, Vector3 scale, OpType op = OpType.Set, int id = 0) { SetGS(frameSt, frameEd, s => scale, op, id); }
    public void SetGS(int frameSt, int frameEd, StateVectorProc proc, OpType op = OpType.Set, int id = 0) { Do(frameSt, frameEd, (v, s) => ((IPEVmeScale)v).SetGS(proc(s), op), id); }
}

class HeadingAssign : Assign<IPEVmeDirection>, IPEVmeDirectionEventOperator
{
    public HeadingAssign(IPEVmeFrameEvent on, Func<IPEVmeEventState, IPEVmeDirection> part) : base(on, part) { }
    public void Set(int frame, Quaternion q, OpType op = OpType.Set, int id = 0) { Set(frame, frame, q, op, id); }
    public void Set(int frame, StateQuaternionProc proc, OpType op = OpType.Set, int id = 0) { Set(frame, frame, proc, op, id); }
    public void Set(int frameSt, int frameEd, Quaternion q, OpType op = OpType.Set, int id = 0) { Do(frameSt, frameEd, (v, s) => v.Set(q, op), id); }
    public void Set(int frameSt, int frameEd, StateQuaternionProc proc, OpType op = OpType.Set, int id = 0) { Do(frameSt, frameEd, (v, s) => v.Set(proc(s), op), id); }
}

class PlaceAssign : Assign<IPEVmePosition>, IPEVmePositionEventOperator
{
    public PlaceAssign(IPEVmeFrameEvent on, Func<IPEVmeEventState, IPEVmePosition> part) : base(on, part) { }
    public void Set(int frame, Vector3 pos, OpType op = OpType.Set, int id = 0) { Set(frame, frame, pos, op, id); }
    public void Set(int frame, StateVectorProc proc, OpType op = OpType.Set, int id = 0) { Set(frame, frame, proc, op, id); }
    public void Set(int frameSt, int frameEd, Vector3 pos, OpType op = OpType.Set, int id = 0) { Do(frameSt, frameEd, (v, s) => v.Set(pos, op), id); }
    public void Set(int frameSt, int frameEd, StateVectorProc proc, OpType op = OpType.Set, int id = 0) { Do(frameSt, frameEd, (v, s) => v.Set(proc(s), op), id); }

    /// По точке на каждый кадр между двумя местами.
    public void MoveRange(int frameSt, int frameEd, Vector3 posSt, Vector3 posEd, int id = 0)
    {
        if (frameSt >= frameEd) return;
        for (int i = frameSt; i <= frameEd; i++) Set(i, Vector3.Lerp(posSt, posEd, (float)(i - frameSt) / (frameEd - frameSt)), OpType.Set, id);
    }

    static void Speed(IPEVmePosition place, Matrix v) { ((Place)place).Shift.V = v; }

    /// Из начала — со скоростью, которой хватит до конца.
    public void Move(int frameSt, int frameEd, Vector3 posSt, Vector3 posEd, int id = 0) { Move(frameSt, frameEd, s => posSt, s => posEd, id); }
    public void Move(int frameSt, int frameEd, StateVectorProc procSt, StateVectorProc procEd, int id = 0)
    {
        if (frameSt >= frameEd) return;
        Do(frameSt, frameSt, (place, s) =>
        {
            Vector3 from = procSt(s), to = procEd(s);
            place.P = from;
            Speed(place, Matrix.Translation((to - from) / (frameEd - frameSt)));
        }, id);
    }

    public void MoveFree(int frameSt, Vector3[] pos, int id = 0) { for (int i = 0; i < pos.Length; i++) Set(frameSt + i, pos[i], OpType.Set, id); }
    public void MoveFree(int frameSt, int frameEd, StateVectorProc proc, int id = 0) { if (frameSt < frameEd) Set(frameSt, frameEd, proc, OpType.Set, id); }

    /// Оттуда, где он окажется, — к месту; там он и остановится.
    public void MoveTo(int frameSt, int frameEd, Vector3 pos, int id = 0) { MoveTo(frameSt, frameEd, s => pos, id); }
    public void MoveTo(int frameSt, int frameEd, StateVectorProc proc, int id = 0)
    {
        if (frameSt >= frameEd) return;
        Do(frameSt, frameSt, (place, s) => Speed(place, Matrix.Translation((proc(s) - place.P) / (frameEd - frameSt))), id);
        Do(frameEd, frameEd, (place, s) => { Speed(place, Matrix.Identity); place.P = proc(s); }, id);
    }
}

class BoneActor : Actor, IPEVmeBone
{
    public readonly BoneStage Now;
    public bool IsTransformed { get; private set; }

    public BoneActor(IPEVmeObject owner) : this(owner, new BoneStage()) { }
    BoneActor(IPEVmeObject owner, BoneStage now) : base(owner, now)
    {
        Now = now;
        T = new MoveAssign(this, s => ((IPEVmeBoneState)s).T);
        R = new TurnAssign(this, s => ((IPEVmeBoneState)s).R);
        P = new PlaceAssign(this, s => ((IPEVmeBoneState)s).P);
        D = new HeadingAssign(this, s => ((IPEVmeBoneState)s).D);
        S = new MoveAssign(this, s => ((IPEVmeBoneState)s).S);
    }

    /// Связанной с другими кости место и направление даёт поза всей модели.
    public void Tie(Func<Limb> limb) { IsTransformed = true; Now.Spot.Limb = Now.Way.Limb = Now.Size.Limb = limb; }

    public Vector3 InitialPosition { get { return Now.Spot.IP; } set { Now.Spot.IP = value; } }
    public IPEVmeBoneState BS { get { return Now; } }
    public IPEVmeVectorValueEventOperator T { get; private set; }
    public IPEVmeQuaternionValueEventOperator R { get; private set; }
    public IPEVmePositionEventOperator P { get; private set; }
    public IPEVmeDirectionEventOperator D { get; private set; }
    public IPEVmeScalingEventOperator S { get; private set; }
    public IPEVmeVectorValueEventOperator Translate { get { return T; } }
    public IPEVmeQuaternionValueEventOperator Rotate { get { return R; } }
    public IPEVmePositionEventOperator Position { get { return P; } }
    public IPEVmeDirectionEventOperator Direction { get { return D; } }
    public IPEVmeScalingEventOperator Scale { get { return S; } }
    public IPEVmeBoneState ToBoneState(IPEVmeEventState state) { return state as IPEVmeBoneState; }
    public IPEVmeBoneState ToBS(IPEVmeEventState state) { return state as IPEVmeBoneState; }
}

class NumberActor : Actor, IPEVmeSingleValueElement
{
    public NumberActor(IPEVmeObject owner) : base(owner, new NumberStage()) { V = new NumberAssign(this, s => ((IPEVmeSingleValueState)s).V); }
    public IPEVmeSingleValueState VS { get { return (NumberStage)State; } }
    public IPEVmeSingleValueEventOperator V { get; private set; }
    public IPEVmeSingleValueEventOperator Value { get { return V; } }
    public IPEVmeSingleValueState ToValueState(IPEVmeEventState state) { return state as IPEVmeSingleValueState; }
    public IPEVmeSingleValueState ToVS(IPEVmeEventState state) { return state as IPEVmeSingleValueState; }
}

class CameraActor : Actor, IPEVmeCameraPosition
{
    public CameraActor(IPEVmeObject owner) : base(owner, new CameraStage())
    {
        T = new MoveAssign(this, s => ((IPEVmeCameraState)s).T);
        P = new PlaceAssign(this, s => ((IPEVmeCameraState)s).P);
    }
    public Vector3 InitialPosition { get { return ((CameraStage)State).Spot.IP; } set { ((CameraStage)State).Spot.IP = value; } }
    public IPEVmeCameraState CS { get { return (CameraStage)State; } }
    public IPEVmeVectorValueEventOperator T { get; private set; }
    public IPEVmePositionEventOperator P { get; private set; }
    public IPEVmeVectorValueEventOperator Translate { get { return T; } }
    public IPEVmePositionEventOperator Position { get { return P; } }
    public IPEVmeCameraState ToCameraState(IPEVmeEventState state) { return state as IPEVmeCameraState; }
    public IPEVmeCameraState ToCS(IPEVmeEventState state) { return state as IPEVmeCameraState; }
}

class LightActor : Actor, IPEVmeLight
{
    public LightActor(IPEVmeObject owner) : base(owner, new LightStage())
    {
        Name = "Light";
        C = new MoveAssign(this, s => ((IPEVmeLightState)s).C);
        D = new MoveAssign(this, s => ((IPEVmeLightState)s).D);
    }
    public IPEVmeLightState LS { get { return (LightStage)State; } }
    public IPEVmeVectorValueEventOperator C { get; private set; }
    public IPEVmeVectorValueEventOperator D { get; private set; }
    public IPEVmeVectorValueEventOperator Color { get { return C; } }
    public IPEVmeVectorValueEventOperator Direction { get { return D; } }
    public IPEVmeLightState ToLightState(IPEVmeEventState state) { return state as IPEVmeLightState; }
    public IPEVmeLightState ToLS(IPEVmeEventState state) { return state as IPEVmeLightState; }
}

class Shooting : IPEVmeCamera
{
    public readonly Actor[] Parts;
    public Shooting(IPEVmeObject owner)
    {
        Pos = new CameraActor(owner) { Name = "CameraPosition" };
        Tgt = new CameraActor(owner) { Name = "CameraTarget" };
        Up = new CameraActor(owner) { Name = "CameraUp" };
        FOV = new NumberActor(owner) { Name = "FOV" };
        FOV.V.Set(0, 45f);
        Parts = new[] { (Actor)Pos, (Actor)Tgt, (Actor)Up, (Actor)FOV };
    }
    public IPEVmeCameraPosition Pos { get; private set; }
    public IPEVmeCameraPosition Tgt { get; private set; }
    public IPEVmeCameraPosition Up { get; private set; }
    public IPEVmeSingleValueElement FOV { get; private set; }
    public IPEVmeCameraPosition Position { get { return Pos; } }
    public IPEVmeCameraPosition Target { get { return Tgt; } }
    /// Камерой управляют, если у неё есть хоть одно событие, кроме исходного угла.
    public bool Enable { get { return Pos.EventCount + Tgt.EventCount + Up.EventCount > 0 || FOV.EventCount > 1; } }
    public Vector3 GetCameraPos() { return Pos.CS.T.PV; }
    public Vector3 GetCameraTgt() { return Tgt.CS.T.PV; }
    public Vector3 GetCameraUp() { return Vector3.Normalize(Up.CS.T.PV); }
    public Matrix GetViewMatrix() { return Matrix.LookAtLH(GetCameraPos(), GetCameraTgt(), GetCameraUp()); }
}

/// Несколько участников сразу: событие получает каждый.
class Group<T> : IPEVmeGroup where T : class, IPEVmeEventElement
{
    protected readonly List<T> List;
    protected Group(IEnumerable<T> list) { List = list.ToList(); }

    public int GroupCount { get { return List.Count; } }
    public int EventCount { get { return List.Sum(e => e.EventCount); } }
    public int LastFrame { get { return List.Count == 0 ? 0 : Math.Max(0, List.Max(e => e.LastFrame)); } }
    public bool IsRunning { get { return List.Any(e => e.IsRunning); } }
    public void ClearGroup() { List.Clear(); }
    public void AddElement(IPEVmeEventElement el) { List.Add((T)el); }
    public void AddElements(params IPEVmeEventElement[] elArr) { List.AddRange(elArr.Cast<T>()); }
    public void RemoveElement(IPEVmeEventElement el) { List.Remove((T)el); }
    public IPEVmeEventElement GetElement(int index) { return List[index]; }
    public IPEVmeEventElement[] GetGroupElements() { return List.ToArray<IPEVmeEventElement>(); }
    public void ForEach<E>(Action<E> proc) where E : IPEVmeEventElement { foreach (var e in List) proc((E)(IPEVmeEventElement)e); }
    public void ForEach<E>(Action<int, E> proc) where E : IPEVmeEventElement { for (int i = 0; i < List.Count; i++) proc(i, (E)(IPEVmeEventElement)List[i]); }
    public void ClearEvents() { List.ForEach(e => e.ClearEvents()); }
    public void SetEvent(int frame, PEVmeEvent ev, int id = 0) { List.ForEach(e => e.SetEvent(frame, ev, id)); }
    public void SetEvent(int frame, Action ev, int id = 0) { List.ForEach(e => e.SetEvent(frame, ev, id)); }
    public void SetEvent(int frameSt, int frameEd, PEVmeEvent ev, int id = 0) { List.ForEach(e => e.SetEvent(frameSt, frameEd, ev, id)); }
    public void SetEvent(int frameSt, int frameEd, Action ev, int id = 0) { List.ForEach(e => e.SetEvent(frameSt, frameEd, ev, id)); }
    public PEVmeEvent[] GetEvents(int frame, int id = 0) { return List.SelectMany(e => e.GetEvents(frame, id)).ToArray(); }
    public void RemoveEvent(PEVmeEvent ev) { List.ForEach(e => e.RemoveEvent(ev)); }
    public void RemoveEvent(int frame, int id = 0) { List.ForEach(e => e.RemoveEvent(frame, id)); }
    public void RunEvent(int frame, int id = 0) { List.ForEach(e => e.RunEvent(frame, id)); }
}

class AnyGroup : Group<IPEVmeEventElement> { public AnyGroup() : base(new IPEVmeEventElement[0]) { } }

class BoneGroup : Group<IPEVmeBone>, IPEVmeGroupBone
{
    public BoneGroup(IEnumerable<IPEVmeBone> list) : base(list) { }
    public void AddBone(IPEVmeBone el) { List.Add(el); }
    public void AddBones(params IPEVmeBone[] elArr) { List.AddRange(elArr); }
    public void RemoveBone(IPEVmeBone el) { List.Remove(el); }
    public IPEVmeBone[] GetGroupBones() { return List.ToArray(); }
    public IPEVmeBone GetBone(int boneIndex) { return List[boneIndex]; }
}

class MorphGroup : Group<IPEVmeSingleValueElement>, IPEVmeGroupMorph
{
    public MorphGroup(IEnumerable<IPEVmeSingleValueElement> list) : base(list) { }
    public void AddMorph(IPEVmeSingleValueElement el) { List.Add(el); }
    public void AddMorphs(params IPEVmeSingleValueElement[] elArr) { List.AddRange(elArr); }
    public void RemoveMorph(IPEVmeSingleValueElement el) { List.Remove(el); }
    public IPEVmeSingleValueElement[] GetGroupMorphs() { return List.ToArray(); }
    public IPEVmeSingleValueElement GetMorph(int boneIndex) { return List[boneIndex]; }
}

/// Кость в позе: свои поворот, сдвиг и масштаб и итоговое положение с учётом родителей, придатков и цепочек IK.
class Limb
{
    public Limb Parent, Giver;
    public Chain Chain;
    public bool Linked;
    public Vector3 Offset, Rest;
    public float Ratio = 1f;
    public bool GivesTurn, GivesMove, GivesWorld;
    public Vector3 Move, Size = new Vector3(1f, 1f, 1f);
    public Quaternion Turn = Quaternion.Identity, Bend = Quaternion.Identity;
    public Matrix World = Matrix.Identity;
    /// Поворот и сдвиг с придатком, но без изгиба от IK.
    public Quaternion WholeTurn = Quaternion.Identity;
    public Vector3 WholeMove;

    public Vector3 Place { get { return new Vector3(World.M41, World.M42, World.M43); } }

    /// Положение до придатка и IK: с него начинается каждый пересчёт позы.
    public void Reset() { Bend = WholeTurn = Quaternion.Identity; WholeMove = Vector3.Zero; World = Matrix.Identity; }

    public void Update(bool solve)
    {
        WholeTurn = Turn;
        WholeMove = Move;
        if (GivesTurn && Giver != null)
        {
            var given = GivesWorld ? Quaternion.RotationMatrix(Giver.World) : Giver.GivesTurn ? Giver.WholeTurn : Giver.Turn;
            if (Giver.Linked && !GivesWorld) given *= Giver.Bend;
            WholeTurn = (Ratio == 1f ? given : Quaternion.Slerp(Quaternion.Identity, given, Ratio)) * Turn;
        }
        if (GivesMove && Giver != null) WholeMove = (GivesWorld ? Giver.Place - Giver.Rest : Giver.GivesMove ? Giver.WholeMove : Giver.Move) * Ratio + Move;
        Settle();
        if (solve && Chain != null) Chain.Solve();
    }

    /// Итоговое положение по готовым повороту и сдвигу.
    public void Settle()
    {
        World = Matrix.Scaling(Size) * Matrix.RotationQuaternion(Linked ? WholeTurn * Bend : WholeTurn) * Matrix.Translation(WholeMove + Offset);
        if (Parent != null) World *= Parent.World;
    }
}

/// Цепочка IK: её кости по очереди гнутся, пока конец не дотянется до цели.
class Chain
{
    public class Link { public Limb Limb; public bool Limited; public Vector3 Low, High; }

    /// Ближе этого (в квадрате) конец уже на месте.
    const float NEAR = 1e-8f;
    const float STEEP = 1.535889f;

    public Limb Goal, End;
    public Link[] Links;
    public int Loops;
    public float Limit;
    bool busy;

    bool Near { get { return Vector3.DistanceSquared(Goal.Place, End.Place) < NEAR; } }

    public void Solve()
    {
        // Конец цепочки со своей цепочкой может привести сюда же.
        if (End == null || Links.Length == 0 || busy) return;
        busy = true;
        foreach (var link in Links) link.Limb.Bend = Quaternion.Identity;
        End.Update(true);
        if (!Near)
        {
            for (int i = Links.Length - 1; i >= 0; i--) Links[i].Limb.Update(false);
            End.Update(false);
            for (int loop = 0; loop < Loops && !Near; loop++)
                for (int i = 0; i < Links.Length; i++) Bend(i, loop < Loops / 2);
        }
        busy = false;
    }

    static float Clamp(float v, float low, float high) { return Math.Max(low, Math.Min(high, v)); }
    static bool Free(float low, float high) { return low != 0f || high != 0f; }

    void Bend(int i, bool early)
    {
        var link = Links[i];
        var limb = link.Limb;
        bool x = Free(link.Low.X, link.High.X), y = Free(link.Low.Y, link.High.Y), z = Free(link.Low.Z, link.High.Z);
        if (link.Limited && !x && !y && !z) return;
        var end = Vector3.Normalize(limb.Place - End.Place);
        var goal = Vector3.Normalize(limb.Place - Goal.Place);
        var axis = Vector3.Cross(end, goal);
        var around = limb.Parent == null ? Matrix.Identity : limb.Parent.World;
        around.M41 = around.M42 = around.M43 = 0f;
        // Кости с одной свободной осью первую половину раз гнутся только вокруг неё.
        if (link.Limited && early && (x ? 1 : 0) + (y ? 1 : 0) + (z ? 1 : 0) == 1)
        {
            var own = x ? Vector3.UnitX : y ? Vector3.UnitY : Vector3.UnitZ;
            axis = Vector3.Dot(axis, Vector3.TransformNormal(own, around)) >= 0f ? own : -own;
        }
        else axis = Vector3.Normalize(Vector3.TransformNormal(axis, Matrix.Transpose(around)));
        float angle = Math.Min((float)Math.Acos(Clamp(Vector3.Dot(end, goal), -1f, 1f)), Limit * (i + 1));
        limb.Bend *= Quaternion.RotationAxis(axis, angle);
        if (link.Limited) limb.Bend = Quaternion.Invert(limb.WholeTurn) * Limited(link, limb.WholeTurn * limb.Bend, early);
        for (int n = i; n >= 0; n--) Links[n].Limb.Settle();
        End.Update(false);
    }

    /// Тот же поворот, но углы в пределах. Порядок осей — тот, где пределы не доходят до прямого угла.
    static Quaternion Limited(Link link, Quaternion turn, bool early)
    {
        var m = Matrix.RotationQuaternion(turn);
        Func<float, float, float, float> keep = (v, low, high) =>
        {
            if (v >= low && v <= high) return v;
            float edge = v < low ? low : high, back = 2f * edge - v;
            // Сначала угол отражается от предела, под конец — упирается в него.
            return early && back >= low && back <= high ? back : edge;
        };
        Func<float, float> steep = sine => Clamp((float)Math.Asin(Clamp(sine, -1f, 1f)), -STEEP, STEEP);
        Func<Vector3, float, float, float, Quaternion> about = (axis, v, low, high) => Quaternion.RotationAxis(axis, keep(v, low, high));
        Func<float, Quaternion> x = v => about(Vector3.UnitX, v, link.Low.X, link.High.X);
        Func<float, Quaternion> y = v => about(Vector3.UnitY, v, link.Low.Y, link.High.Y);
        Func<float, Quaternion> z = v => about(Vector3.UnitZ, v, link.Low.Z, link.High.Z);
        const float right = (float)Math.PI / 2f;
        if (link.Low.X > -right && link.High.X < right)
            return z((float)Math.Atan2(m.M12, m.M22)) * x(steep(-m.M32)) * y((float)Math.Atan2(m.M31, m.M33));
        if (link.Low.Y > -right && link.High.Y < right)
            return x((float)Math.Atan2(m.M23, m.M33)) * y(steep(-m.M13)) * z((float)Math.Atan2(m.M12, m.M11));
        return y((float)Math.Atan2(m.M31, m.M11)) * z(steep(-m.M21)) * x((float)Math.Atan2(m.M23, m.M22));
    }
}

/// Кости модели в нужном порядке счёта.
class Skeleton
{
    public readonly Limb[] Limbs;
    readonly Limb[] order;
    readonly HashSet<Limb> tied = new HashSet<Limb>();

    public Skeleton(IPXPmx pmx)
    {
        var of = new Dictionary<IPXBone, Limb>();
        foreach (var bone in pmx.Bone) if (!of.ContainsKey(bone)) of.Add(bone, new Limb());
        Func<IPXBone, Limb> find = bone => { Limb limb; return bone != null && of.TryGetValue(bone, out limb) ? limb : null; };
        Action<Limb> tie = limb => { if (limb != null) tied.Add(limb); };
        foreach (var pair in of)
        {
            IPXBone bone = pair.Key;
            var limb = pair.Value;
            limb.Rest = bone.Position;
            limb.Parent = find(bone.Parent);
            limb.Offset = limb.Parent == null ? limb.Rest : limb.Rest - bone.Parent.Position.ToVector3();
            limb.GivesTurn = bone.IsAppendRotation;
            limb.GivesMove = bone.IsAppendTranslation;
            limb.GivesWorld = bone.IsAppendLocal;
            if (limb.Parent != null) { tie(limb); tie(limb.Parent); }
            if (limb.GivesTurn || limb.GivesMove)
            {
                limb.Giver = find(bone.AppendParent);
                limb.Ratio = bone.AppendRatio;
                tie(limb); tie(limb.Giver);
            }
            if (!bone.IsIK) continue;
            limb.Chain = new Chain
            {
                Goal = limb, End = find(bone.IK.Target), Loops = Math.Min(bone.IK.LoopCount, 256), Limit = bone.IK.Angle,
                Links = bone.IK.Links.Where(l => find(l.Bone) != null).Select(l => new Chain.Link
                {
                    Limb = find(l.Bone), Limited = l.IsLimit, Low = Vector3.Minimize(l.Low, l.High), High = Vector3.Maximize(l.Low, l.High),
                }).ToArray(),
            };
            tie(limb); tie(limb.Chain.End);
            foreach (var link in limb.Chain.Links) { link.Limb.Linked = limb.Chain.End != null; tie(link.Limb); }
        }
        Limbs = pmx.Bone.Select(find).ToArray();
        // Кости, которые считают после физики, идут вторыми.
        order = of.OrderBy(p => p.Key.IsAfterPhysics).ThenBy(p => p.Key.Level).Select(p => p.Value).ToArray();
    }

    /// Связана ли кость с другими: одиночке хватит своего сдвига.
    public bool Tied(Limb limb) { return tied.Contains(limb); }

    public void Update()
    {
        foreach (var limb in order) limb.Reset();
        foreach (var limb in order) limb.Update(true);
    }
}

/// События движения модели: кости, морфы, камера и свет.
class Show : IPEVme
{
    /// Окно с «Проигрывателем движений».
    public static IPEPMDViewConnector Screen;

    Skeleton skeleton;
    Shooting camera;
    LightActor light;

    public IList<IPEVmeBone> Bone { get; private set; }
    public IList<IPEVmeSingleValueElement> Morph { get; private set; }
    public IPEVmeCamera Camera { get { return camera; } }
    public IPEVmeLight Light { get { return light; } }
    public IPEVmeGroupBone GroupBone { get; private set; }
    public IPEVmeGroupMorph GroupMorph { get; private set; }
    public IPEPmd Pmd { get; private set; }
    public IPXPmx Pmx { get; private set; }
    public bool EnablePmd { get; private set; }
    public bool EnablePmx { get; private set; }

    public Show() { Clear(); }

    public static Show Make(object[] a)
    {
        var vme = new Show();
        if (a.Length > 0) vme.Init((IPEPmd)a[0]);
        return vme;
    }

    public int LastFrame
    {
        get
        {
            var all = Bone.Where(b => b.Enable).Cast<IPEVmeFrameEvent>();
            if (camera.Enable) all = all.Concat(camera.Parts);
            if (light.Enable) all = all.Concat(new[] { light });
            return all.Select(e => e.LastFrame).Concat(new[] { 0 }).Max();
        }
    }

    void Check(string name)
    {
        if (EnablePmd) throw new Exception("Нельзя добавить состояние инициализации.");
        if (string.IsNullOrEmpty(name)) throw new Exception("Пустые имена недопустимы.");
    }

    public IPEVmeBone AddBone(string name, Vector3 pos)
    {
        Check(name);
        var bone = new BoneActor(this) { Name = name, InitialPosition = pos };
        Bone.Add(bone);
        GroupBone = CreateGroupBone();
        return bone;
    }

    public IPEVmeSingleValueElement AddMorph(string name)
    {
        Check(name);
        var morph = new NumberActor(this) { Name = name };
        Morph.Add(morph);
        GroupMorph = CreateGroupMorph();
        return morph;
    }

    void Remove<T>(IList<T> list, T item)
    {
        if (EnablePmd) throw new Exception("Не может быть удален в состоянии инициализации.");
        list.Remove(item);
    }
    public void RemoveBone(IPEVmeBone bone) { Remove(Bone, bone); }
    public void RemoveMorph(IPEVmeSingleValueElement morph) { Remove(Morph, morph); }

    public IPEVmeGroupBone CreateGroupBone(bool all = true) { return new BoneGroup(all ? Bone : new IPEVmeBone[0]); }
    public IPEVmeGroupBone CreateGroupBone(params int[] index) { return new BoneGroup(index.Where(i => i >= 0 && i < Bone.Count).Select(i => Bone[i])); }
    public IPEVmeGroupMorph CreateGroupMorph(bool all = true) { return new MorphGroup(all ? Morph : new IPEVmeSingleValueElement[0]); }
    public IPEVmeGroupMorph CreateGroupMorph(params int[] index) { return new MorphGroup(index.Where(i => i >= 0 && i < Morph.Count).Select(i => Morph[i])); }

    public void Clear()
    {
        Bone = new List<IPEVmeBone>();
        Morph = new List<IPEVmeSingleValueElement>();
        GroupBone = CreateGroupBone();
        GroupMorph = CreateGroupMorph();
        camera = new Shooting(this);
        light = new LightActor(this);
        skeleton = null;
        EnablePmd = EnablePmx = false;
    }

    /// Участники по модели; имена берутся у той, которую дал плагин.
    void Fill(IPXPmx pmx, IEnumerable<string> morphs)
    {
        skeleton = new Skeleton(pmx);
        for (int i = 0; i < pmx.Bone.Count; i++)
        {
            var bone = new BoneActor(this) { Name = pmx.Bone[i].Name, InitialPosition = pmx.Bone[i].Position };
            var limb = skeleton.Limbs[i];
            if (skeleton.Tied(limb)) bone.Tie(() => { Pose(); return limb; });
            Bone.Add(bone);
        }
        foreach (string name in morphs) Morph.Add(new NumberActor(this) { Name = name });
        GroupBone = CreateGroupBone();
        GroupMorph = CreateGroupMorph();
        Pose();
    }

    public void Init(IPEPmd pmd = null)
    {
        Clear();
        Pmd = pmd ?? Old.From(PXCPlugin.PXCBridge.Builder.Pmx());
        Fill(Old.Into(Pmd), Pmd.Expression.Select(m => m.Name));
        EnablePmd = true;
    }

    public void InitFromPmx(IPXPmx pmx = null)
    {
        Clear();
        Pmx = pmx ?? Figures.Pmx();
        Fill(Pmx, Pmx.Morph.Select(m => m.Name));
        EnablePmx = true;
    }

    void Pose()
    {
        if (skeleton == null) return;
        int count = Math.Min(Bone.Count, skeleton.Limbs.Length);
        for (int i = 0; i < count; i++)
        {
            var now = ((BoneActor)Bone[i]).Now;
            var limb = skeleton.Limbs[i];
            limb.Move = now.Move.PV; limb.Turn = now.Turn.PV; limb.Size = now.Size.PV;
        }
        skeleton.Update();
    }

    public IPEVmeResult Run() { return Run(0, LastFrame); }
    public IPEVmeResult Run(int begin, int end)
    {
        try
        {
            var bones = Bone.Cast<BoneActor>().ToArray();
            var morphs = Morph.Cast<NumberActor>().ToArray();
            bool filming = camera.Enable, lit = light.EventCount > 0;
            var all = bones.Concat<Actor>(morphs).Concat(filming ? camera.Parts : new Actor[0]).Concat(new Actor[] { light }).ToList();
            var take = new Take(begin, end, bones.Select(b => b.Name).ToArray(), morphs.Select(m => m.Name).ToArray(), filming, lit);
            foreach (var actor in all) actor.Begin(begin);
            var ids = all.SelectMany(a => a.Ids).Distinct().OrderBy(i => i).ToArray();
            for (int frame = begin; frame <= end; frame++)
            {
                foreach (int id in ids)
                {
                    foreach (var morph in morphs) morph.Step(frame, id);
                    foreach (var bone in bones) bone.Step(frame, id);
                    Pose();
                    if (filming) foreach (var part in camera.Parts) part.Step(frame, id);
                    light.Step(frame, id);
                }
                take.Shoot(frame - begin, bones, morphs, camera, light);
                foreach (var actor in all) if (actor.Enable) actor.Next();
            }
            return take;
        }
        catch (Exception e)
        {
            // Дословно, как у старого редактора: этого окна его перевод не коснулся.
            MessageBox.Show("イベント実行に失敗しました." + Environment.NewLine + "> " + e.Message, "エラー", MessageBoxButtons.OK, MessageBoxIcon.Exclamation);
            return null;
        }
    }

    static Vector3 Mix(IPEVector3 a, IPEVector3 b, float x, float y, float z)
    {
        return new Vector3(a.X + (b.X - a.X) * x, a.Y + (b.Y - a.Y) * y, a.Z + (b.Z - a.Z) * z);
    }

    /// Назначить по событию каждому кадру готового движения.
    public void SetVmd(IPEVmd vmd)
    {
        if (Pmd == null) return;
        int last = vmd.Bone.Cast<IPEVmdFrameKey>().Concat(vmd.Morph).Concat(vmd.VisibleIK).Select(k => k.FrameIndex).Concat(new[] { 0 }).Max();
        var bones = vmd.Bone.ToLookup(k => k.BoneIndex);
        for (int i = 0; i < Bone.Count && i < Pmd.Bone.Count; i++)
        {
            int index = vmd.GetBoneIndex(Bone[i].Name);
            // До первого ключа кость стоит как в модели.
            if (index < 0) continue;
            var line = new Line<IPEVmdBoneKey>(new[] { new BoneKey() }.Concat(bones[index]));
            var kind = Pmd.Bone[i].Kind;
            bool moves = kind == BoneKind.IK || kind == BoneKind.RotateMove;
            for (int frame = 0; frame <= last; frame++)
            {
                if (moves) Bone[i].T.Set(frame, line.At(frame, (a, b, x) => Mix(a.Translation, b.Translation, Curve.At(b.IplX, x), Curve.At(b.IplY, x), Curve.At(b.IplZ, x))));
                Bone[i].R.Set(frame, line.At(frame, (a, b, x) => Quaternion.Slerp(new Q(a.Rotation), new Q(b.Rotation), Curve.At(b.IplR, x))));
            }
        }
        var morphs = vmd.Morph.ToLookup(k => k.MorphIndex);
        foreach (var morph in Morph)
        {
            int index = vmd.GetMorphIndex(morph.Name);
            if (index < 0) continue;
            var line = new Line<IPEVmdMorphKey>(new[] { new MorphKey() }.Concat(morphs[index]));
            for (int frame = 0; frame <= last; frame++) morph.V.Set(frame, line.At(frame, (a, b, x) => a.Value + (b.Value - a.Value) * x));
        }
        if (vmd.Camera.Count > 0) Film(new Line<IPEVmdCameraKey>(new[] { new CameraKey { Position = new V3(0f, 10f, 0f), Distance = -35f, FOV = 45 } }.Concat(vmd.Camera)));
        if (vmd.Light.Count > 0)
        {
            var line = new Line<IPEVmdLightKey>(new[] { new LightKey() }.Concat(vmd.Light));
            for (int frame = 0; frame <= line.Last; frame++)
            {
                light.C.Set(frame, line.At(frame, (a, b, x) => Mix(a.Color, b.Color, x, x, x)));
                light.D.Set(frame, line.At(frame, (a, b, x) => Mix(a.Direction, b.Direction, x, x, x)));
            }
        }
    }

    void Film(Line<IPEVmdCameraKey> line)
    {
        for (int frame = 0; frame <= line.Last; frame++)
        {
            var center = line.At(frame, (a, b, x) => Mix(a.Position, b.Position, Curve.At(b.IplX, x), Curve.At(b.IplY, x), Curve.At(b.IplZ, x)));
            var angle = line.At(frame, (a, b, x) => { float part = Curve.At(b.IplR, x); return Mix(a.Angle, b.Angle, part, part, part); });
            float distance = line.At(frame, (a, b, x) => a.Distance + (b.Distance - a.Distance) * Curve.At(b.IplD, x));
            var turn = Matrix.RotationYawPitchRoll(-angle.Y, -angle.X, -angle.Z);
            var ahead = Vector3.TransformNormal(Vector3.UnitZ, turn);
            var place = center + distance * ahead;
            camera.Pos.P.Set(frame, place);
            camera.Tgt.P.Set(frame, distance < 0f ? center : place + ahead);
            camera.Up.P.Set(frame, Vector3.TransformNormal(Vector3.UnitY, turn));
            camera.FOV.V.Set(frame, line.At(frame, (a, b, x) => a.FOV + (b.FOV - a.FOV) * Curve.At(b.IplFOV, x)));
        }
    }

    /// Назначить кадрам готовый результат; кости и морфы узнаются по именам.
    public void SetVmeResult(IPEVmeResult result)
    {
        if (result == null || result.FrameCount <= 0) return;
        var frames = Enumerable.Range(result.StartFrame, result.FrameCount);
        if (result.EnableBone)
            for (int i = 0; i < result.BoneCount; i++)
            {
                string name = result.GetBoneNames()[i];
                var bone = Bone.FirstOrDefault(b => b.Name == name);
                if (bone == null) continue;
                foreach (int frame in frames)
                {
                    var shot = result.GetBoneResult(frame, i);
                    if (shot != null) { bone.T.Set(frame, shot.T); bone.R.Set(frame, shot.R); bone.S.Set(frame, shot.S); }
                }
            }
        if (result.EnableMorph)
            for (int i = 0; i < result.MorphCount; i++)
            {
                string name = result.GetMorphNames()[i];
                var morph = Morph.FirstOrDefault(m => m.Name == name);
                if (morph == null) continue;
                foreach (int frame in frames) { var shot = result.GetMorphResult(frame, i); if (shot != null) morph.V.Set(frame, shot.V); }
            }
        foreach (int frame in frames)
        {
            var film = result.EnableCamera ? result.GetCameraResult(frame) : null;
            if (film != null) { camera.Pos.P.Set(frame, film.Pos); camera.Tgt.P.Set(frame, film.Tgt); camera.Up.P.Set(frame, film.Up); camera.FOV.V.Set(frame, film.FOV); }
            var lamp = result.EnableLight ? result.GetLightResult(frame) : null;
            if (lamp != null) { light.C.Set(frame, lamp.C); light.D.Set(frame, lamp.D); }
        }
    }

    public bool Preview(PEVmePreviewOption option = null) { return EnablePmd ? Preview(Pmd, option) : EnablePmx && Preview(Pmx, option); }
    public bool Preview(IPEPmd pmd, PEVmePreviewOption option = null)
    {
        return Play(option, LastFrame, () => Screen.BootupVmdView(pmd ?? Pmd, null), (begin, end) => Screen.SetVmeEvent(this, begin, end));
    }
    public bool Preview(IPXPmx pmx, PEVmePreviewOption option = null)
    {
        return Play(option, LastFrame, () => Screen.BootupVmdView(pmx ?? Pmx, null), (begin, end) => Screen.SetVmeEvent(this, begin, end));
    }

    /// Открыть «Проигрыватель движений» и показать в нём кадры; без пределов — все.
    public static bool Play(PEVmePreviewOption option, int last, Action open, Action<int, int> give)
    {
        if (Screen == null) return false;
        option = option ?? new PEVmePreviewOption(0, last);
        open();
        give(Math.Max(0, option.BeginFrame), option.EndFrame > 0 ? option.EndFrame : last);
        Screen.ShowBoneVmdView = option.ShowBone;
        Screen.PlayVmdView();
        return true;
    }
}

/// Кадр одной кости; по умолчанию — поза участника, которого выключили.
class BoneShot : IPEVmeBoneResult
{
    public Vector3 T { get; set; }
    public Quaternion R { get; set; }
    public Vector3 S { get; set; }
    public Vector3 Translation { get { return T; } }
    public Quaternion Rotation { get { return R; } }
    public Vector3 Scale { get { return S; } }
    public BoneShot() { Clear(); }
    public void Clear() { T = S = Vector3.Zero; R = Quaternion.Identity; }
}

class MorphShot : IPEVmeMorphResult
{
    public float V { get; set; }
    public float Value { get { return V; } }
    public void Clear() { V = 0f; }
}

class CameraShot : IPEVmeCameraResult
{
    public Vector3 Pos { get; set; }
    public Vector3 Tgt { get; set; }
    public Vector3 Up { get; set; }
    public float FOV { get; set; }
    public Vector3 Position { get { return Pos; } }
    public Vector3 Target { get { return Tgt; } }
    public void Clear() { Pos = Tgt = Up = Vector3.Zero; FOV = 45f; }
}

class LightShot : IPEVmeLightResult
{
    public Vector3 C { get; set; }
    public Vector3 D { get; set; }
    public Vector3 Color { get { return C; } }
    public Vector3 Direction { get { return D; } }
    public void Clear() { C = D = Vector3.Zero; }
}

/// Что получилось после выполнения событий: по кадрам.
class Take : IPEVmeResult
{
    readonly BoneShot[,] bones;
    readonly MorphShot[,] morphs;
    readonly CameraShot[] camera;
    readonly LightShot[] light;
    readonly string[] boneNames, morphNames;
    public int StartFrame { get; private set; }
    public int FrameCount { get; private set; }

    public Take(int begin, int end, string[] boneNames, string[] morphNames, bool filming, bool lit)
    {
        StartFrame = begin;
        FrameCount = end - begin + 1;
        if (boneNames.Length > 0) { this.boneNames = boneNames; bones = new BoneShot[boneNames.Length, FrameCount]; }
        if (morphNames.Length > 0) { this.morphNames = morphNames; morphs = new MorphShot[morphNames.Length, FrameCount]; }
        if (filming) camera = new CameraShot[FrameCount];
        if (lit) light = new LightShot[FrameCount];
    }

    public void Shoot(int at, BoneActor[] actors, NumberActor[] numbers, IPEVmeCamera film, IPEVmeLight lamp)
    {
        for (int i = 0; i < actors.Length; i++)
        {
            bones[i, at] = new BoneShot();
            if (actors[i].Enable) { var now = actors[i].Now; bones[i, at].T = now.Move.PV; bones[i, at].R = now.Turn.PV; bones[i, at].S = now.Size.PV; }
        }
        for (int i = 0; i < numbers.Length; i++) morphs[i, at] = new MorphShot { V = numbers[i].Enable ? numbers[i].VS.V.PV : 0f };
        if (camera != null) camera[at] = new CameraShot { Pos = film.Pos.CS.P.PV, Tgt = film.Tgt.CS.P.PV, Up = film.Up.CS.P.PV, FOV = film.FOV.VS.V.PV };
        if (light != null) light[at] = new LightShot { C = lamp.LS.C.PV, D = lamp.LS.D.PV };
    }

    public bool EnableBone { get { return bones != null; } }
    public bool EnableMorph { get { return morphs != null; } }
    public bool EnableCamera { get { return camera != null; } }
    public bool EnableLight { get { return light != null; } }
    public int BoneCount { get { return boneNames == null ? -1 : boneNames.Length; } }
    public int MorphCount { get { return morphNames == null ? -1 : morphNames.Length; } }
    public string[] GetBoneNames() { return boneNames == null ? null : (string[])boneNames.Clone(); }
    public string[] GetMorphNames() { return morphNames == null ? null : (string[])morphNames.Clone(); }

    T At<T>(T[] list, int frame) where T : class { int at = frame - StartFrame; return list != null && at >= 0 && at < list.Length ? list[at] : null; }
    T At<T>(T[,] list, int frame, int index) where T : class
    {
        int at = frame - StartFrame;
        return list != null && index >= 0 && index < list.GetLength(0) && at >= 0 && at < FrameCount ? list[index, at] : null;
    }
    public IPEVmeBoneResult GetBoneResult(int frame, int boneIndex) { return At(bones, frame, boneIndex); }
    public IPEVmeBoneResult Bone(int frame, int boneIndex) { return At(bones, frame, boneIndex); }
    public IPEVmeMorphResult GetMorphResult(int frame, int morphIndex) { return At(morphs, frame, morphIndex); }
    public IPEVmeMorphResult Morph(int frame, int morphIndex) { return At(morphs, frame, morphIndex); }
    public IPEVmeCameraResult GetCameraResult(int frame) { return At(camera, frame); }
    public IPEVmeCameraResult Camera(int frame) { return At(camera, frame); }
    public IPEVmeLightResult GetLightResult(int frame) { return At(light, frame); }
    public IPEVmeLightResult Light(int frame) { return At(light, frame); }

    public IPEVmd ToMotionVmd(bool preSkip = false)
    {
        var vmd = new Motion();
        // Номера ключей — места в списке имён, поэтому повторы и пустые имена в нём не пропадают.
        if (boneNames != null) vmd.SetBoneNames(boneNames);
        for (int i = 0; i < BoneCount; i++)
        {
            int index = vmd.GetBoneIndex(boneNames[i]);
            if (index < 0) continue;
            for (int at = 0; at < FrameCount; at++) vmd.Bone.Add(new BoneKey(StartFrame + at, index, new V3(bones[i, at].T), new Q(bones[i, at].R)));
        }
        if (morphNames != null) vmd.SetMorphNames(morphNames);
        for (int i = 0; i < MorphCount; i++)
        {
            int index = vmd.GetMorphIndex(morphNames[i]);
            if (index < 0) continue;
            for (int at = 0; at < FrameCount; at++) vmd.Morph.Add(new MorphKey { FrameIndex = StartFrame + at, MorphIndex = index, Value = morphs[i, at].V });
        }
        if (preSkip) vmd.TrimStartBlankKeys();
        return vmd;
    }

    /// Разница углов по короткой дуге.
    static float Turned(float from, float to)
    {
        float d = to - from;
        const float half = (float)Math.PI;
        return d < -half ? d + 2f * half : d > half ? d - 2f * half : d;
    }

    public IPEVmd ToCameraVmd(bool preSkip = false, bool margin = false)
    {
        if (camera == null) return null;
        var vmd = new Motion();
        vmd.SetModelNameForCameraLight();
        V3 past = null, sum = null;
        for (int at = 0; at < FrameCount; at++)
        {
            var shot = camera[at];
            var up = shot.Up == Vector3.Zero ? Vector3.UnitY : shot.Up;
            var ahead = shot.Tgt == shot.Pos ? Vector3.UnitZ : Vector3.Normalize(Vector3.Subtract(shot.Tgt, shot.Pos));
            var turn = -Q.Dir(ahead, up, Vector3.UnitZ, Vector3.UnitY).ToRad();
            // Углы идут без скачков через пол-оборота.
            sum = past == null ? turn : sum + new V3(Turned(past.X, turn.X), Turned(past.Y, turn.Y), Turned(past.Z, turn.Z));
            past = turn;
            // Промежуток оставляет ключи через кадр, но последний есть всегда.
            if (margin && at % 2 == 1 && at < FrameCount - 1) continue;
            vmd.Camera.Add(new CameraKey
            {
                FrameIndex = StartFrame + at, FOV = (int)shot.FOV, IsPers = true, Position = new V3(shot.Tgt), Angle = new V3(sum), Distance = -Vector3.Distance(shot.Pos, shot.Tgt),
            });
        }
        if (preSkip) vmd.TrimStartBlankKeys();
        return vmd;
    }

    public IPEVmd ToLightVmd(bool preSkip = false)
    {
        if (light == null) return null;
        var vmd = new Motion();
        vmd.SetModelNameForCameraLight();
        for (int at = 0; at < FrameCount; at++) vmd.Light.Add(new LightKey { FrameIndex = StartFrame + at, Color = new V3(light[at].C), Direction = new V3(light[at].D) });
        if (preSkip) vmd.TrimStartBlankKeys();
        return vmd;
    }

    public bool Preview(IPEPmd pmd, PEVmePreviewOption option = null)
    {
        return pmd != null && Show.Play(option, FrameCount - 1, () => Show.Screen.BootupVmdView(pmd, null), (begin, end) => Show.Screen.SetVmeEvent(this, begin, end));
    }
}

/// Путь через точки: ломаная или гладкая кривая, расстояние считается вдоль ломаной.
class Path3 : IPEVmePath
{
    PEVmePathType kind = PEVmePathType.Spline;
    readonly List<Vector3> points = new List<Vector3>();
    double[] far = new double[0];
    /// Вторые производные гладкой кривой в точках.
    double[][] bend = new double[3][];

    public PEVmePathType PathType { get { return kind; } set { kind = value; Lay(); } }
    public double RangeMin { get { return 0.0; } }
    public double RangeMax { get { return far.Length == 0 ? 0.0 : far[far.Length - 1]; } }
    public void Clear() { points.Clear(); Lay(); }
    public void SetPoint(Vector3[] pos) { points.Clear(); points.AddRange(pos); Lay(); }
    public void AddPoint(Vector3 pos) { points.Add(pos); Lay(); }
    public double GetDistanceAtPoint(int pos) { return pos < 0 || pos >= far.Length ? -1.0 : far[pos]; }

    void Lay()
    {
        far = new double[points.Count];
        for (int i = 1; i < far.Length; i++) far[i] = far[i - 1] + Vector3.Distance(points[i - 1], points[i]);
        bend = Enumerable.Range(0, 3).Select(axis => Bends(points.Select(p => (double)p[axis]).ToArray())).ToArray();
    }

    /// Естественный кубический сплайн: на концах кривая не гнётся.
    double[] Bends(double[] y)
    {
        int last = y.Length - 1;
        var second = new double[y.Length];
        if (last < 2) return second;
        double[] slope = new double[y.Length], rest = new double[y.Length];
        for (int i = 1; i < last; i++)
        {
            double a = Step(i - 1), b = Step(i), p = 2.0 * (a + b) - a * slope[i - 1];
            slope[i] = b / p;
            rest[i] = (6.0 * ((y[i + 1] - y[i]) / b - (y[i] - y[i - 1]) / a) - a * rest[i - 1]) / p;
        }
        for (int i = last - 1; i > 0; i--) second[i] = rest[i] - slope[i] * second[i + 1];
        return second;
    }

    /// Длина отрезка; совпавшие точки не делят на ноль.
    double Step(int i) { return Math.Max(far[i + 1] - far[i], 1e-9); }

    public Vector3 GetPathPoint(double d)
    {
        if (points.Count == 0) return Vector3.Zero;
        if (points.Count == 1) return points[0];
        if (kind == PEVmePathType.Linear) d = Math.Max(0.0, Math.Min(RangeMax, d));
        int i = 0;
        while (i < points.Count - 2 && far[i + 1] < d) i++;
        double h = Step(i), b = (d - far[i]) / h, a = 1.0 - b;
        Func<int, float> axis = n =>
        {
            double v = a * points[i][n] + b * points[i + 1][n];
            if (kind == PEVmePathType.Spline) v += ((a * a * a - a) * bend[n][i] + (b * b * b - b) * bend[n][i + 1]) * h * h / 6.0;
            return (float)v;
        };
        return new Vector3(axis(0), axis(1), axis(2));
    }

    public Vector3[] GetPathPoints(double v) { return GetPathPoints(RangeMin, RangeMax, v); }
    public Vector3[] GetPathPoints(double st, double ed, double v) { return v <= 0.0 ? null : GetPathPoints(st, ed, d => v); }
    public Vector3[] GetPathPoints(Func<double, double> velProc) { return GetPathPoints(RangeMin, RangeMax, velProc); }
    public Vector3[] GetPathPoints(double st, double ed, Func<double, double> velProc)
    {
        var list = new List<Vector3>();
        for (double d = st; d <= ed;)
        {
            list.Add(GetPathPoint(d));
            double v = velProc(d);
            if (v == 0.0) break;
            d += v;
        }
        return list.ToArray();
    }
    public Vector3[] GetPathPoints(int frameSt, int frameEd, Func<int, double> proc)
    {
        var list = new List<Vector3>();
        for (int i = frameSt; i <= frameEd; i++) list.Add(GetPathPoint(proc(i)));
        return list.ToArray();
    }

    void FromList<T>(IList<T> list, int count, Func<T, IPEVector3> place)
    {
        SetPoint(list.Take(count < 0 ? list.Count : count).Select(item => new V3(place(item)).ToVector3()).ToArray());
    }
    public void SetPointFromBone(IPEPmd pmd, int maxCount = -1) { FromList(pmd.Bone, maxCount, b => b.Position); }
    public void SetPointFromVertex(IPEPmd pmd, int maxCount = -1) { FromList(pmd.Vertex, maxCount, v => v.Position); }

    public void RegisterPositionEvent(IPEVmePositionEventOperator op, int frame, Vector3[] pos, int id = 0)
    {
        for (int i = 0; i < pos.Length; i++) op.Set(frame + i, pos[i], OpType.Set, id);
    }

    /// Куда смотреть в каждой точке: на ту, что дальше на `interval`. Первые кадры повторяют первое направление.
    public Vector3[] CreateFrontDirections(Vector3[] pos, int interval, bool sameLength = true)
    {
        var ways = Enumerable.Range(0, Math.Max(0, pos.Length - interval)).Select(i => Vector3.Normalize(pos[i + interval] - pos[i])).ToArray();
        return ways.Length == 0 || !sameLength ? ways : Enumerable.Repeat(ways[0], interval).Concat(ways).ToArray();
    }

    public void RegisterDirectionEvent(IPEVmeDirectionEventOperator op, int frame, Vector3[] dir, int id = 0)
    {
        for (int i = 0; i < dir.Length; i++) op.Set(frame + i, Q.Dir(dir[i], Vector3.UnitY, -Vector3.UnitZ, Vector3.UnitY), OpType.Set, id);
    }
}
