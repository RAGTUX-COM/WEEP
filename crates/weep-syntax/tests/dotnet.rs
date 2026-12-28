//! The C# and F# pack's rung 0 (`docs/csharp.md`, "Rung 0: text"): the
//! grammars' colours on Fleet's keys, their symbols, folds, brackets and
//! comments, and `complete-statement`'s form for C#.

use std::path::Path;
use weep_syntax::indent::{after_line, Step};
use weep_syntax::symbols::{crumb_at, declared, outline, searched};
use weep_syntax::{complete_statement, Highlighter, Language, Shows, SymbolKind, SyntaxTree};

/// The C# file Fleet 1.48 was shown (`docs/fleet-probe.md`, "C# and F#: the
/// colours of a file").
const SHAPES_CS: &str = r#"// Shapes and their areas.
using System;
using System.Collections.Generic;
using static System.Math;

namespace App.Geometry;

/// <summary>A shape.</summary>
[Serializable]
public abstract class Shape : IComparable<Shape>, IDisposable
{
    public const int Limit = 10;
    private static readonly double Pi = 3.14;
    protected int width = 0x1F;
    public string Name { get; set; } = "s";
    public event EventHandler? Changed;

    protected Shape(int width, string name = "s")
    {
        this.width = width;
        Name = name ?? throw new ArgumentNullException(nameof(name));
    }

    public abstract double Area();

    public virtual int CompareTo(Shape? other) => Area().CompareTo(other?.Area() ?? 0);

    public void Dispose() { }
}

public sealed class Square(int side) : Shape(side, "square")
{
    public override double Area() => Pow(width, 2) * 2.5f + 1_000L;
}

public record Point(int X, int Y);

public struct Size { public int W; public int H; }

public interface IDrawable { void Draw(); }

public enum Color { Red, Green = 2, Blue }

public delegate void Handler(object sender, int count);

internal static class Program
{
    static async Task<int> Main(string[] args)
    {
        var shapes = new List<Shape> { new Square(3) };
        char c = 'x';
        bool ok = true && !false;
        object? none = null;
        string text = $"item {shapes.Count + 1}: {c}\n" + @"raw\d" + """raw""";
        foreach (var s in shapes)
        {
            if (s is Square { } sq && sq.Area() > Limit)
            {
                continue;
            }
            else if (s == null) break;
        }
        for (int i = 0; i < 10; i++) { Console.WriteLine(i); }
        try
        {
            await Task.Delay(10);
            int n = checked(args.Length switch { 0 => 1, _ => 2 });
        }
        catch (InvalidOperationException e) when (e.Message != "")
        {
            throw;
        }
        finally
        {
            Console.WriteLine(typeof(Shape).Name);
        }
        // TODO: more
        return default;
    }
}
"#;

/// The F# file Fleet 1.48 was shown.
const SHAPES_FS: &str = r#"/// Shapes and their areas.
module App.Shapes

open System
open System.Collections.Generic

// A comment
(* A block comment *)
[<Literal>]
let Limit = 10

let mutable count = 0

type Color =
    | Red
    | Green of int
    | Blue

type Point = { X: int; Y: float }

type Shape(width: int, name: string) =
    inherit Object()
    member this.Width = width
    member val Name = name with get, set
    abstract member Area: unit -> float
    default this.Area() = float width * 2.5 + 0x1F
    static member Make(w) = Shape(w, "s")
    interface IDisposable with
        member _.Dispose() = ()

type IDrawable =
    abstract Draw: unit -> unit

exception ShapeError of string

let area (shape: Shape) : float = shape.Area()

let rec fact n = if n <= 1 then 1 else n * fact (n - 1)

let describe color =
    match color with
    | Red -> "red"
    | Green n when n > 0 -> sprintf "green %d" n
    | _ -> $"other {color}\n"

let fetch url =
    async {
        let! data = Async.Sleep 10
        use stream = new IO.MemoryStream()
        for i in 1 .. 10 do
            printfn "item %d: %A" i data
        while count < Limit do
            count <- count + 1
        try
            return Some 'c'
        with
        | :? ArgumentException as e -> return None
    }

let numbers = [ 1; 2; 3 ] |> List.map (fun x -> x * 2) |> List.filter (fun x -> x > 2)
let flags = (true, false, null, @"raw\d", """raw""", 2.5f, 1000L)

module Inner =
    let helper () = ignore ()

// TODO: more
[<EntryPoint>]
let main argv =
    printfn "%A" (area (Shape(1, "s")), Red)
    0
"#;

/// `source`'s spans as their bytes and keys, the tree's checked against
/// the whole text's.
fn placed(language: Language, source: &str) -> Vec<(usize, usize, &'static str)> {
    let tree = SyntaxTree::parse(language, source).unwrap();
    let mut highlighter = Highlighter::new();
    let whole = highlighter.highlight(language, source.as_bytes());
    assert_eq!(
        whole,
        highlighter.highlight_tree(&tree, source, 0..source.len())
    );
    whole
        .into_iter()
        .map(|span| (span.range.start, span.range.end, span.attribute))
        .collect()
}

/// The byte where the `nth` (from 0) `needle` stands after the first
/// `after` in `source`.
fn find(source: &str, after: &str, needle: &str, nth: usize) -> usize {
    let from = source.find(after).unwrap_or_else(|| panic!("no {after:?}"));
    let mut at = from;
    for _ in 0..=nth {
        at = source[at..]
            .find(needle)
            .map(|i| at + i)
            .unwrap_or_else(|| panic!("no {needle:?} after {after:?}"));
        at += 1;
    }
    at - 1
}

/// The key painted at byte `at`; None when nothing paints it, or only
/// keys whose colour is the text's in Fleet's themes (a name, a
/// punctuation mark: what Fleet leaves unpainted).
fn key_at(spans: &[(usize, usize, &'static str)], at: usize) -> Option<&'static str> {
    let found: Vec<&'static str> = spans
        .iter()
        .filter(|(start, end, _)| *start <= at && at < *end)
        .map(|(_, _, key)| *key)
        .collect();
    assert!(found.len() <= 1, "{at}: {found:?}");
    found.first().copied().filter(|key| {
        !matches!(
            *key,
            "identifier"
                | "identifier.variable"
                | "identifier.parameter"
                | "punctuation"
                | "punctuation.operator"
        )
    })
}

const KW: Option<&str> = Some("keyword");
const TYPE: Option<&str> = Some("identifier.type");
const CALL: Option<&str> = Some("identifier.function.call");
const DECL: Option<&str> = Some("identifier.function.declaration");
const FIELD: Option<&str> = Some("identifier.field");
const CONST: Option<&str> = Some("identifier.constant");
const NUM: Option<&str> = Some("number");
const STR: Option<&str> = Some("string");
const THIS: Option<&str> = Some("identifier.this");
const META: Option<&str> = Some("metadata");

/// Each row's token, the `nth` after `after`, painted with `key`.
fn check(language: Language, source: &str, rows: &[(&str, &str, usize, Option<&str>)]) {
    let spans = placed(language, source);
    for &(after, token, nth, key) in rows {
        let at = find(source, after, token, nth);
        assert_eq!(key_at(&spans, at), key, "{token:?} after {after:?}");
    }
}

/// Every token of the probe's C# file with the key Fleet's colour is (the
/// probe's table; `None` the text's colour), in the order they stand.
#[test]
fn shapes_cs_is_painted_as_fleet_paints_it() {
    check(
        Language::CSharp,
        SHAPES_CS,
        &[
            (
                "// Shapes",
                "// Shapes and their areas.",
                0,
                Some("comment"),
            ),
            ("using System;", "using", 0, KW),
            ("using System;", "System", 0, TYPE),
            ("Collections.Generic", "Collections", 0, TYPE),
            ("Collections.Generic", "Generic", 0, TYPE),
            ("using static", "static", 0, KW),
            ("System.Math", "Math", 0, TYPE),
            ("namespace App", "namespace", 0, KW),
            ("namespace App", "App", 0, TYPE),
            ("App.Geometry", "Geometry", 0, TYPE),
            ("/// <summary>", "///", 0, Some("comment.doc")),
            ("/// <summary>", "summary", 0, Some("comment.doc")),
            ("[Serializable]", "[", 0, None),
            ("[Serializable]", "Serializable", 0, TYPE),
            ("public abstract class Shape", "public", 0, KW),
            ("public abstract class Shape", "abstract", 0, KW),
            ("public abstract class Shape", "class", 0, KW),
            ("public abstract class Shape", "Shape", 0, TYPE),
            ("IComparable<Shape>", "IComparable", 0, TYPE),
            ("IComparable<Shape>", "<", 0, None),
            ("IComparable<Shape>", "Shape", 0, TYPE),
            ("IDisposable", "IDisposable", 0, TYPE),
            ("public const int Limit", "const", 0, KW),
            ("public const int Limit", "int", 0, KW),
            ("public const int Limit", "Limit", 0, FIELD),
            ("Limit = 10", "10", 0, NUM),
            ("static readonly double Pi", "readonly", 0, KW),
            ("static readonly double Pi", "double", 0, KW),
            ("static readonly double Pi", "Pi", 0, FIELD),
            ("Pi = 3.14", "3.14", 0, NUM),
            ("protected int width", "width", 0, FIELD),
            ("width = 0x1F", "0x1F", 0, NUM),
            ("public string Name", "string", 0, KW),
            ("public string Name", "Name", 0, FIELD),
            ("{ get;", "get", 0, KW),
            ("get; set;", "set", 0, KW),
            ("set; } = \"s\"", "\"s\"", 0, STR),
            ("public event", "event", 0, KW),
            ("public event", "EventHandler", 0, TYPE),
            ("EventHandler?", "?", 0, None),
            ("EventHandler?", "Changed", 0, FIELD),
            ("protected Shape(", "Shape", 0, TYPE),
            ("protected Shape(", "width", 0, None),
            ("protected Shape(", "name", 0, None),
            ("this.width", "this", 0, KW),
            ("this.width", "width", 0, FIELD),
            ("this.width = width", "width", 1, None),
            ("Name = name", "Name", 0, None),
            ("Name = name", "name", 0, None),
            ("?? throw", "throw", 0, KW),
            ("throw new", "new", 0, KW),
            ("throw new", "ArgumentNullException", 0, TYPE),
            ("nameof(name)", "nameof", 0, KW),
            ("nameof(name)", "name", 1, None),
            ("abstract double Area", "Area", 0, CALL),
            ("virtual int CompareTo", "CompareTo", 0, CALL),
            ("CompareTo(Shape?", "Shape", 0, TYPE),
            ("Shape? other)", "other", 0, None),
            ("=> Area()", "Area", 0, CALL),
            (").CompareTo(other", "CompareTo", 0, CALL),
            ("?.Area()", "Area", 0, CALL),
            ("?? 0)", "0", 0, NUM),
            ("public void Dispose", "void", 0, KW),
            ("public void Dispose", "Dispose", 0, CALL),
            ("sealed class Square", "sealed", 0, KW),
            ("sealed class Square", "Square", 0, TYPE),
            ("Square(int side)", "side", 0, None),
            (": Shape(side", "Shape", 0, TYPE),
            ("\"square\"", "\"square\"", 0, STR),
            ("public override double", "override", 0, KW),
            ("Pow(width", "Pow", 0, CALL),
            ("Pow(width", "width", 0, None),
            ("Pow(width, 2)", "2", 0, NUM),
            ("2.5f", "2.5f", 0, NUM),
            ("1_000L", "1_000L", 0, NUM),
            ("public record Point", "record", 0, KW),
            ("public record Point", "Point", 0, TYPE),
            ("int X", "X", 0, FIELD),
            ("int Y", "Y", 0, FIELD),
            ("public struct Size", "struct", 0, KW),
            (
                "public struct Size",
                "Size",
                0,
                Some("identifier.typeParameter"),
            ),
            ("public int W", "W", 0, FIELD),
            ("public int H", "H", 0, FIELD),
            ("public interface IDrawable", "interface", 0, KW),
            ("public interface IDrawable", "IDrawable", 0, TYPE),
            ("void Draw", "Draw", 0, CALL),
            ("public enum Color", "enum", 0, KW),
            (
                "public enum Color",
                "Color",
                0,
                Some("identifier.typeParameter"),
            ),
            ("{ Red", "Red", 0, CONST),
            ("Green = 2", "Green", 0, CONST),
            ("Green = 2", "2", 0, NUM),
            ("Blue }", "Blue", 0, CONST),
            ("public delegate void Handler", "delegate", 0, KW),
            ("public delegate void Handler", "Handler", 0, TYPE),
            ("object sender", "object", 0, KW),
            ("object sender", "sender", 0, None),
            ("internal static class Program", "internal", 0, KW),
            ("internal static class Program", "Program", 0, TYPE),
            ("static async Task", "async", 0, KW),
            ("Task<int>", "Task", 0, TYPE),
            ("Task<int>", "int", 0, KW),
            ("Main(string[] args)", "Main", 0, CALL),
            ("Main(string[] args)", "string", 0, KW),
            ("Main(string[] args)", "args", 0, None),
            ("var shapes", "var", 0, KW),
            ("var shapes", "shapes", 0, None),
            ("new List<Shape>", "new", 0, KW),
            ("new List<Shape>", "List", 0, TYPE),
            ("new List<Shape>", "Shape", 0, TYPE),
            ("new Square(3)", "Square", 0, TYPE),
            ("new Square(3)", "3", 0, NUM),
            ("char c", "char", 0, KW),
            ("'x'", "'x'", 0, STR),
            ("bool ok", "bool", 0, KW),
            ("= true", "true", 0, KW),
            ("!false", "false", 0, KW),
            ("object? none = null", "null", 0, KW),
            ("$\"item", "$", 0, STR),
            ("$\"item", "item", 0, STR),
            ("{shapes", "{", 0, STR),
            ("{shapes", "shapes", 0, None),
            ("shapes.Count", "Count", 0, FIELD),
            ("Count + 1}", "+", 0, None),
            ("Count + 1}", "1", 0, NUM),
            ("Count + 1}", "}", 0, None),
            ("1}: {c}", ":", 0, STR),
            ("1}: {c}", "{", 0, STR),
            ("1}: {c}", "c", 0, None),
            ("{c}", "}", 0, None),
            ("{c}\\n", "\\n", 0, STR),
            ("@\"raw", "@\"raw\\d\"", 0, STR),
            ("\"\"\"raw", "\"\"\"raw\"\"\"", 0, STR),
            ("foreach (var s in", "foreach", 0, KW),
            ("foreach (var s in", "var", 0, KW),
            ("foreach (var s in", "in", 0, KW),
            ("in shapes)", "shapes", 0, None),
            ("if (s is", "if", 0, KW),
            ("s is Square", "is", 0, KW),
            ("s is Square", "Square", 0, TYPE),
            ("} sq", "sq", 0, None),
            ("sq.Area", "Area", 0, CALL),
            ("> Limit)", "Limit", 0, None),
            ("continue;", "continue", 0, KW),
            ("else if", "else", 0, KW),
            ("null) break", "break", 0, KW),
            ("for (int i", "for", 0, KW),
            ("Console.WriteLine(i)", "Console", 0, None),
            ("Console.WriteLine(i)", "WriteLine", 0, CALL),
            ("try\n", "try", 0, KW),
            ("await Task", "await", 0, KW),
            ("await Task", "Task", 0, None),
            ("Task.Delay", "Delay", 0, CALL),
            ("checked(", "checked", 0, KW),
            ("args.Length", "Length", 0, FIELD),
            ("Length switch", "switch", 0, KW),
            ("_ => 2", "_", 0, None),
            ("catch (", "catch", 0, KW),
            ("catch (", "InvalidOperationException", 0, TYPE),
            ("Exception e)", "e)", 0, None),
            ("when (", "when", 0, KW),
            ("e.Message", "Message", 0, FIELD),
            ("throw;", "throw", 0, KW),
            ("finally", "finally", 0, KW),
            ("typeof(Shape)", "typeof", 0, KW),
            ("typeof(Shape)", "Shape", 0, TYPE),
            ("typeof(Shape).Name", "Name", 0, FIELD),
            ("// TODO", "// TODO: more", 0, Some("comment")),
            ("return default", "return", 0, KW),
            ("return default", "default", 0, KW),
        ],
    );
}

/// The same for the probe's F# file.
#[test]
fn shapes_fs_is_painted_as_fleet_paints_it() {
    check(
        Language::FSharp,
        SHAPES_FS,
        &[
            (
                "/// Shapes",
                "/// Shapes and their areas.",
                0,
                Some("comment.doc"),
            ),
            ("module App", "module", 0, KW),
            ("module App", "App", 0, TYPE),
            ("App.Shapes", "Shapes", 0, TYPE),
            ("open System\n", "open", 0, KW),
            ("open System\n", "System", 0, TYPE),
            ("Collections.Generic", "Collections", 0, TYPE),
            ("Collections.Generic", "Generic", 0, TYPE),
            ("// A comment", "// A comment", 0, Some("comment")),
            ("(* A block", "(* A block comment *)", 0, Some("comment")),
            ("[<Literal>]", "[<", 0, META),
            ("[<Literal>]", "Literal", 0, TYPE),
            ("[<Literal>]", ">]", 0, META),
            ("let Limit", "let", 0, KW),
            ("let Limit", "Limit", 0, None),
            ("Limit = 10", "10", 0, NUM),
            ("let mutable", "mutable", 0, KW),
            ("mutable count", "count", 0, None),
            ("type Color", "type", 0, KW),
            ("type Color", "Color", 0, TYPE),
            ("| Red", "Red", 0, CONST),
            ("| Green of", "Green", 0, CONST),
            ("Green of int", "of", 0, KW),
            ("Green of int", "int", 0, TYPE),
            ("| Blue", "Blue", 0, CONST),
            ("type Point", "Point", 0, TYPE),
            ("{ X: int", "X", 0, FIELD),
            ("{ X: int", "int", 0, TYPE),
            ("Y: float", "Y", 0, FIELD),
            ("Y: float", "float", 0, TYPE),
            ("type Shape(", "Shape", 0, TYPE),
            ("(width: int", "width", 0, None),
            ("(width: int", "int", 0, TYPE),
            ("name: string", "name", 0, None),
            ("name: string", "string", 0, TYPE),
            ("inherit Object", "inherit", 0, KW),
            ("inherit Object", "Object", 0, TYPE),
            ("member this.Width", "member", 0, KW),
            ("member this.Width", "this", 0, THIS),
            ("member this.Width", "Width", 0, FIELD),
            ("Width = width", "width", 0, None),
            ("member val Name", "val", 0, KW),
            ("member val Name", "Name", 0, FIELD),
            ("with get, set", "with", 0, KW),
            ("with get, set", "get", 0, None),
            ("with get, set", "set", 0, None),
            ("abstract member Area", "abstract", 0, KW),
            ("abstract member Area", "Area", 0, DECL),
            ("unit -> float", "unit", 0, TYPE),
            ("unit -> float", "float", 0, TYPE),
            ("default this.Area", "default", 0, KW),
            ("default this.Area", "this", 0, THIS),
            ("default this.Area", "Area", 0, DECL),
            ("= float width", "float", 0, CALL),
            ("float width", "width", 0, None),
            ("* 2.5", "2.5", 0, NUM),
            ("+ 0x1F", "0x1F", 0, NUM),
            ("static member Make", "static", 0, KW),
            (
                "static member Make",
                "Make",
                0,
                Some("identifier.method.static"),
            ),
            ("Make(w)", "w", 0, None),
            ("= Shape(w", "Shape", 0, CALL),
            ("Shape(w, \"s\")", "\"s\"", 0, STR),
            ("interface IDisposable", "interface", 0, KW),
            ("interface IDisposable", "IDisposable", 0, TYPE),
            ("IDisposable with", "with", 0, KW),
            ("member _.Dispose", "_", 0, THIS),
            ("member _.Dispose", "Dispose", 0, DECL),
            ("type IDrawable", "IDrawable", 0, TYPE),
            ("abstract Draw", "Draw", 0, DECL),
            ("exception ShapeError", "exception", 0, KW),
            ("exception ShapeError", "ShapeError", 0, TYPE),
            ("ShapeError of string", "string", 0, TYPE),
            ("let area", "area", 0, DECL),
            ("(shape: Shape)", "shape", 0, None),
            ("(shape: Shape)", "Shape", 0, TYPE),
            (") : float", "float", 0, TYPE),
            ("= shape.Area()", "shape", 0, None),
            ("= shape.Area()", "Area", 0, CALL),
            ("let rec fact", "rec", 0, KW),
            ("let rec fact", "fact", 0, DECL),
            ("fact n", "n", 0, None),
            ("= if n", "if", 0, KW),
            ("then 1", "then", 0, KW),
            ("else n", "else", 0, KW),
            ("n * fact", "fact", 0, CALL),
            ("let describe", "describe", 0, DECL),
            ("match color", "match", 0, KW),
            ("match color with", "with", 0, KW),
            ("| Red ->", "Red", 0, None),
            ("\"red\"", "\"red\"", 0, STR),
            ("| Green n", "Green", 0, None),
            ("when n", "when", 0, KW),
            ("sprintf", "sprintf", 0, CALL),
            ("\"green %d\"", "\"green %d\"", 0, STR),
            ("$\"other", "$\"other ", 0, STR),
            ("{color}", "{", 0, STR),
            ("{color}", "color", 0, None),
            ("{color}", "}", 0, STR),
            ("{color}\\n", "\\n", 0, STR),
            ("let fetch", "fetch", 0, DECL),
            ("async {", "async", 0, CALL),
            ("let! data", "let!", 0, KW),
            ("Async.Sleep", "Async", 0, None),
            ("Async.Sleep", "Sleep", 0, CALL),
            ("Sleep 10", "10", 0, NUM),
            ("use stream", "use", 0, KW),
            ("= new IO", "new", 0, KW),
            ("IO.MemoryStream", "IO", 0, TYPE),
            ("IO.MemoryStream", "MemoryStream", 0, TYPE),
            ("for i in", "for", 0, KW),
            ("for i in", "in", 0, KW),
            ("10 do", "do", 0, KW),
            ("printfn \"item", "printfn", 0, CALL),
            ("\"item %d: %A\"", "\"item %d: %A\"", 0, STR),
            ("while count", "while", 0, KW),
            ("< Limit", "Limit", 0, None),
            ("        try", "try", 0, KW),
            ("return Some", "return", 0, KW),
            ("return Some", "Some", 0, CALL),
            ("'c'", "'c'", 0, STR),
            (":? ArgumentException", ":?", 0, None),
            (":? ArgumentException", "ArgumentException", 0, TYPE),
            ("ArgumentException as e", "as", 0, KW),
            ("return None", "None", 0, None),
            ("let numbers", "numbers", 0, None),
            ("[ 1;", "1", 0, NUM),
            ("List.map", "List", 0, None),
            ("List.map", "map", 0, CALL),
            ("(fun x", "fun", 0, KW),
            ("List.filter", "filter", 0, CALL),
            ("let flags", "true", 0, KW),
            ("let flags", "false", 0, KW),
            ("let flags", "null", 0, KW),
            ("@\"raw", "@\"raw\\d\"", 0, STR),
            ("\"\"\"raw", "\"\"\"raw\"\"\"", 0, STR),
            ("2.5f", "2.5f", 0, NUM),
            ("1000L", "1000L", 0, NUM),
            ("module Inner", "module", 0, KW),
            ("module Inner", "Inner", 0, TYPE),
            ("let helper", "helper", 0, DECL),
            ("ignore ()", "ignore", 0, CALL),
            ("// TODO", "// TODO: more", 0, Some("comment")),
            ("[<EntryPoint>]", "EntryPoint", 0, TYPE),
            ("let main", "main", 0, DECL),
            ("main argv", "argv", 0, None),
            ("(area (Shape", "area", 0, CALL),
            ("(area (Shape", "Shape", 0, CALL),
            ("Shape(1", "1", 0, NUM),
            ("Red)", "Red", 0, None),
        ],
    );
}

/// What Fleet's files did not show, painted by analogy (estimates,
/// `docs/fleet-probe.md`).
#[test]
fn the_rest_is_painted_by_analogy() {
    let cs = r#"#region Fields
#if DEBUG
int a = 1;
#else
int b = 2;
#endif
#endregion
class Box<T> where T : class
{
    T value;
    public T this[int i] => value;
    void M(Func<int, int> f) { var q = from x in list where x > 0 select x; f(x => x + 1); M<int>(null); }
    string s = $"{a,5:D2}";
}
"#;
    check(
        Language::CSharp,
        cs,
        &[
            ("#region", "#", 0, META),
            ("#region", "region", 0, META),
            ("#region Fields", "Fields", 0, Some("comment")),
            ("#if DEBUG", "if", 0, META),
            ("#else", "#else", 0, Some("comment")),
            ("#else", "int b", 0, Some("comment")),
            ("#endif", "endif", 0, META),
            ("class Box<T>", "T", 0, TYPE),
            ("where T", "where", 0, KW),
            ("where T", "T", 0, TYPE),
            ("T value", "T", 0, TYPE),
            ("this[int i]", "this", 0, KW),
            ("Func<int, int> f", "f", 0, None),
            ("from x in", "from", 0, KW),
            ("where x", "where", 0, KW),
            ("select x", "select", 0, KW),
            ("f(x =>", "x", 0, None),
            ("M<int>(null)", "M", 0, CALL),
            ("{a,5:D2}", "a", 0, None),
            ("{a,5:D2}", ":D2", 0, STR),
        ],
    );
    let fs = r#"namespace Demo.Core
let (|Even|Odd|) n = if n % 2 = 0 then Even else Odd
let xs = [| 1; 2 |] |> Array.map (fun x -> x + 1)
let inline twice (f: 'T -> 'T) x = f (f x)
type Box<'T> = { Value: 'T }
"#;
    check(
        Language::FSharp,
        fs,
        &[
            ("namespace Demo", "namespace", 0, KW),
            ("namespace Demo", "Demo", 0, TYPE),
            ("Demo.Core", "Core", 0, TYPE),
            ("Array.map", "map", 0, CALL),
            ("let inline", "inline", 0, KW),
            ("let inline twice", "twice", 0, DECL),
            ("(f: 'T", "'T", 0, TYPE),
            ("type Box<'T>", "Box", 0, TYPE),
            ("{ Value", "Value", 0, FIELD),
        ],
    );
    let generic = "type Box<'T> = { Value: 'T }\n";
    assert_eq!(
        symbols(Language::FSharp, generic),
        [
            row("Box", SymbolKind::Struct, 0),
            row("Value: 'T", SymbolKind::Field, 1)
        ]
    );
    let fsi = "module App.Shapes\n\nval area: shape: Shape -> float\n";
    check(
        Language::FSharpSignature,
        fsi,
        &[
            ("module App", "module", 0, KW),
            ("App.Shapes", "Shapes", 0, TYPE),
            ("val area", "val", 0, KW),
            ("val area", "area", 0, DECL),
            ("shape: Shape", "Shape", 0, TYPE),
            ("-> float", "float", 0, TYPE),
        ],
    );
}

#[test]
fn a_dotnet_file_is_its_language() {
    let of = |p: &str| Language::from_path(Path::new(p));
    for p in ["Program.cs", "build.csx", "SRC/A.CS"] {
        assert_eq!(of(p), Some(Language::CSharp), "{p}");
    }
    for p in ["Shapes.fs", "script.fsx", "build.fsscript"] {
        assert_eq!(of(p), Some(Language::FSharp), "{p}");
    }
    assert_eq!(of("Shapes.fsi"), Some(Language::FSharpSignature));
    assert_eq!(Language::CSharp.display_name(), "C#");
    assert_eq!(Language::FSharp.display_name(), "F#");
    assert_eq!(Language::FSharpSignature.display_name(), "F#");
    assert_eq!(Language::CSharp.line_comment(), Some("// "));
    assert_eq!(Language::CSharp.block_comment(), Some(("/*", "*/")));
    assert_eq!(Language::FSharp.block_comment(), Some(("(*", "*)")));
    assert!(Language::CSharp.reports_syntax_errors());
    assert!(!Language::FSharp.reports_syntax_errors());
    assert!(!Language::FSharpSignature.reports_syntax_errors());
    for language in [
        Language::CSharp,
        Language::FSharp,
        Language::FSharpSignature,
    ] {
        assert!(Highlighter::new().supports(language));
    }
}

/// `source`'s symbols as (signature, kind, depth).
fn symbols(language: Language, source: &str) -> Vec<(String, SymbolKind, usize)> {
    SyntaxTree::parse(language, source)
        .unwrap()
        .symbols(source)
        .into_iter()
        .map(|s| (s.signature, s.kind, s.depth))
        .collect()
}

fn row(signature: &str, kind: SymbolKind, depth: usize) -> (String, SymbolKind, usize) {
    (signature.to_string(), kind, depth)
}

#[test]
fn csharp_types_and_members_are_symbols() {
    use SymbolKind::*;
    assert_eq!(
        symbols(Language::CSharp, SHAPES_CS),
        [
            row("App.Geometry", Module, 0),
            row("Shape", Class, 1),
            row("Limit: int", Constant, 2),
            row("Pi: double", Field, 2),
            row("width: int", Field, 2),
            row("Name: string", Key, 2),
            row("Changed: EventHandler?", Field, 2),
            row("Shape(int width, string name = \"s\")", Method, 2),
            row("Area(): double", Method, 2),
            row("CompareTo(Shape? other): int", Method, 2),
            row("Dispose(): void", Method, 2),
            row("Square(int side)", Class, 1),
            row("Area(): double", Method, 2),
            row("Point(int X, int Y)", Class, 1),
            row("Size", Struct, 1),
            row("W: int", Field, 2),
            row("H: int", Field, 2),
            row("IDrawable", Trait, 1),
            row("Draw(): void", Method, 2),
            row("Color", Enum, 1),
            row("Red", Variant, 2),
            row("Green", Variant, 2),
            row("Blue", Variant, 2),
            row("Handler(object sender, int count)", Type, 1),
            row("Program", Class, 1),
            row("Main(string[] args): Task<int>", Method, 2),
        ]
    );
    // A block-scoped namespace, a top-level program, an indexer, an
    // operator and a local function (found by Goto alone).
    let source = r#"Console.WriteLine("hi");
int Twice(int x) => x * 2;
namespace A.B
{
    class C
    {
        public int this[int i] => i;
        public static C operator +(C a, C b) => a;
        void M()
        {
            int Local() => 1;
        }
    }
}
"#;
    assert_eq!(
        symbols(Language::CSharp, source),
        [
            row("Twice(int x): int", Function, 0),
            row("A.B", Module, 0),
            row("C", Class, 1),
            row("this[int i]: int", Key, 2),
            row("+(C a, C b): C", Method, 2),
            row("M(): void", Method, 2),
            row("Local(): int", Function, 3),
        ]
    );
    let tree = SyntaxTree::parse(Language::CSharp, source).unwrap();
    let all = tree.symbols(source);
    let local = all.iter().find(|s| s.name == "Local").unwrap();
    assert_eq!(local.shows, Shows::FOUND);
    assert!(outline(&all).iter().any(|s| s.name == "Local"));
    assert!(!declared(&all).iter().any(|s| s.name == "Local"));
    assert!(searched(&all).iter().any(|s| s.name == "Local"));
    assert_eq!(
        crumb_at(&all, source.find("=> 1").unwrap()).as_deref(),
        Some("Local")
    );
    let m = all.iter().find(|s| s.name == "M").unwrap();
    assert_eq!(&source[m.range.clone()], "M");
    assert_eq!(m.container.as_deref(), Some("C"));
}

#[test]
fn fsharp_modules_types_and_lets_are_symbols() {
    use SymbolKind::*;
    assert_eq!(
        symbols(Language::FSharp, SHAPES_FS),
        [
            row("App.Shapes", Module, 0),
            row("Limit", Constant, 1),
            row("count", Variable, 1),
            row("Color", Enum, 1),
            row("Red", Variant, 2),
            row("Green", Variant, 2),
            row("Blue", Variant, 2),
            row("Point", Struct, 1),
            row("X: int", Field, 2),
            row("Y: float", Field, 2),
            row("Shape(width: int, name: string)", Class, 1),
            row("Width", Key, 2),
            row("Name", Key, 2),
            row("Area: unit -> float", Method, 2),
            row("Area()", Method, 2),
            row("Make(w)", Method, 2),
            row("Dispose()", Method, 2),
            row("IDrawable", Trait, 1),
            row("Draw: unit -> unit", Method, 2),
            row("ShapeError", Class, 1),
            row("area (shape: Shape)", Function, 1),
            row("fact n", Function, 1),
            row("describe color", Function, 1),
            row("fetch url", Function, 1),
            row("numbers", Variable, 1),
            row("flags", Variable, 1),
            row("Inner", Module, 1),
            row("helper ()", Function, 2),
            row("main argv", Function, 1),
        ]
    );
    // A signature file's declarations.
    let fsi = "module App.Shapes\n\ntype Shape =\n    member Width: int\n    abstract Area: unit -> float\n\nval area: shape: Shape -> float\nval limit: int\n";
    assert_eq!(
        symbols(Language::FSharpSignature, fsi),
        [
            row("App.Shapes", Module, 0),
            row("Shape", Class, 1),
            row("Width: int", Key, 2),
            row("Area: unit -> float", Method, 2),
            row("area: shape: Shape -> float", Function, 1),
            row("limit: int", Variable, 1),
        ]
    );
    // A namespace's modules; a function's own lets are no symbols.
    let fs =
        "namespace Demo\n\nmodule A =\n    let f x =\n        let inner = x + 1\n        inner\n";
    assert_eq!(
        symbols(Language::FSharp, fs),
        [
            row("Demo", Module, 0),
            row("A", Module, 1),
            row("f x", Function, 2),
        ]
    );
}

#[test]
fn braces_comments_and_offside_blocks_fold() {
    let folds = |language: Language, source: &str| -> Vec<(usize, usize)> {
        SyntaxTree::parse(language, source)
            .unwrap()
            .folds(source)
            .into_iter()
            .map(|f| (f.start_row + 1, f.end_row + 1))
            .collect()
    };
    let cs = "/// <summary>\n/// A.\n/// </summary>\nclass A\n{\n    /* one\n       two */\n    void M()\n    {\n        f(1,\n          2);\n    }\n}\n";
    assert_eq!(
        folds(Language::CSharp, cs),
        [(1, 3), (5, 13), (6, 7), (9, 12), (10, 11)]
    );
    let fs =
        "/// A\n/// B\nlet f x =\n    x + 1\n\n(* one\n   two *)\ntype T =\n    | A\n    | B\n";
    assert_eq!(folds(Language::FSharp, fs), [(3, 4), (6, 7), (8, 10)]);
}

/// The comment and string ranges the spellchecker and the TODO tool read,
/// syntax errors, brackets.
#[test]
fn comments_strings_errors_and_brackets() {
    let cs = "// TODO: one\n/// <summary>Doc</summary>\nvar s = \"// no\" + $\"{x} y\" + 'c'; /* FIXME */\n";
    let tree = SyntaxTree::parse(Language::CSharp, cs).unwrap();
    let texts = |source: &'static str, ranges: Vec<std::ops::Range<usize>>| -> Vec<&'static str> {
        ranges.into_iter().map(|r| &source[r]).collect()
    };
    assert_eq!(
        texts(cs, tree.comments(cs)),
        [
            "// TODO: one",
            "/// <summary>Doc</summary>\n",
            "/* FIXME */"
        ]
    );
    assert_eq!(texts(cs, tree.strings()), ["\"// no\"", "$\"{x} y\""]);
    assert!(tree.problems().is_empty());
    // A C# syntax error is a problem.
    let broken = "class A { void M() { int x = ; } }";
    let tree = SyntaxTree::parse(Language::CSharp, broken).unwrap();
    assert!(!tree.problems().is_empty());
    let fs = "// TODO: one\n/// Doc\nlet s = \"(* no *)\" + $\"{x}\" (* FIXME *)\n";
    let tree = SyntaxTree::parse(Language::FSharp, fs).unwrap();
    assert_eq!(
        texts(fs, tree.comments(fs)),
        ["// TODO: one", "/// Doc", "(* FIXME *)"]
    );
    assert_eq!(texts(fs, tree.strings()), ["\"(* no *)\"", "$\"{x}\""]);
    // F#'s are not: its grammar misreads valid code, a `#nowarn` between a
    // union's cases among it (`Language::reports_syntax_errors`).
    let valid = "type Args =\n    | A of int\n#nowarn 44\n    | B of bool\n";
    let tree = SyntaxTree::parse(Language::FSharp, valid).unwrap();
    assert!(tree.tree().root_node().has_error());
    assert!(tree.problems().is_empty());
}

/// C#'s real-looking code of every construct parses clean.
#[test]
fn csharp_of_every_kind_parses_clean() {
    let source = r#"#nullable enable
using Alias = System.Collections.Generic.Dictionary<string, int>;
global using static System.Console;

Console.WriteLine("top-level");
namespace Demo
{
    file sealed class Repo<T> where T : class, new()
    {
        private readonly List<T> _items = [];
        public required string Name { get; init; }
        public static implicit operator int(Repo<T> r) => r._items.Count;
        ~Repo() { }
        public async IAsyncEnumerable<int> Stream([EnumeratorCancellation] CancellationToken ct = default)
        {
            await foreach (var i in Source(ct)) { yield return i; }
        }
        public void Patterns(object o)
        {
            var r = o switch
            {
                int n when n > 0 => "pos",
                string { Length: > 3 } s => s,
                [1, 2, .. var rest] => "list",
                null or not int => "other",
                _ => throw new ArgumentException(nameof(o)),
            };
            string raw = $$"""
                {"name": "{{Name}}"}
                """;
            Span<byte> buf = stackalloc byte[16];
            lock (this) { }
            Func<int, int> f = static x => x * 2;
            var w = o with { };
        }
    }
    public readonly record struct Point(int X, int Y);
    public interface IShape { double Area { get; } static abstract IShape Create(); }
    [Flags] public enum Mode : byte { None = 0, A = 1 << 0 }
}
"#;
    let tree = SyntaxTree::parse(Language::CSharp, source).unwrap();
    assert!(tree.problems().is_empty(), "{:?}", tree.problems());
    let script =
        "#r \"nuget: Newtonsoft.Json, 13.0.1\"\nusing Newtonsoft.Json;\nConsole.WriteLine(1);\n";
    let tree = SyntaxTree::parse(Language::CSharp, script).unwrap();
    assert!(tree.problems().is_empty(), "{:?}", tree.problems());
}

fn complete(language: Language, text: &str) -> String {
    let caret = text.find('|').expect("a caret");
    let text = text.replacen('|', "", 1);
    let tree = SyntaxTree::parse(language, &text);
    let edit = complete_statement(language, &text, tree.as_ref(), caret, "    ").expect("an edit");
    let mut out = text.clone();
    let inserted = format!("{}|{}", &edit.text[..edit.caret], &edit.text[edit.caret..]);
    out.replace_range(edit.range, &inserted);
    out
}

/// C#'s statements end `;`, its heads take a braced body, a list's items
/// a `,`; F#'s close brackets and strings and end nothing.
#[test]
fn complete_statement_ends_csharp_with_a_semicolon_or_a_body() {
    for (before, after) in [
        ("var x = f(1|\n", "var x = f(1);|\n"),
        ("Console.WriteLine(\"hi|\n", "Console.WriteLine(\"hi\");|\n"),
        ("int y = 2|\n", "int y = 2;|\n"),
        ("int y = 2;|\n", "int y = 2;\n|\n"),
        ("if (x > 1|\n", "if (x > 1) {\n    |\n}\n"),
        (
            "foreach (var s in xs)|\n",
            "foreach (var s in xs) {\n    |\n}\n",
        ),
        ("class A|\n", "class A {\n    |\n}\n"),
        ("[Serializable]|\n", "[Serializable]\n|\n"),
        ("using System|\n", "using System;|\n"),
        (
            "class A\n{\n    void M(|\n}\n",
            "class A\n{\n    void M() {\n        |\n    }\n}\n",
        ),
        (
            "class A\n{\n    public int X|\n}\n",
            "class A\n{\n    public int X;|\n}\n",
        ),
        (
            "interface I\n{\n    void M(|\n}\n",
            "interface I\n{\n    void M();|\n}\n",
        ),
        (
            "class A\n{\n    abstract void M(|\n}\n",
            "class A\n{\n    abstract void M();|\n}\n",
        ),
        (
            "var a = new[] {\n    f(1|\n};\n",
            "var a = new[] {\n    f(1),|\n};\n",
        ),
    ] {
        assert_eq!(complete(Language::CSharp, before), after, "{before:?}");
    }
    for (before, after) in [
        ("let x = f (1|\n", "let x = f (1)|\n"),
        ("let s = \"hi|\n", "let s = \"hi\"|\n"),
        ("let y = 2|\n", "let y = 2\n|\n"),
    ] {
        assert_eq!(complete(Language::FSharp, before), after, "{before:?}");
    }
}

/// Razor and Blazor (decision 10): C#'s colours, HTML's for the elements
/// (a layer of HTML's grammar), Razor's words as `metadata`; all by
/// analogy (estimates: Fleet's probe showed no Razor file).
#[test]
fn razor_is_csharp_with_html_elements() {
    let source = r#"@page "/counter"
@using System.Linq
@inject ILogger<Counter> Logger
@* A comment *@

<h1>Counter</h1>
<p role="status">Current count: @currentCount</p>
@if (currentCount > 3)
{
    <p>Many</p>
}
<button class="btn" @onclick="IncrementCount">Click me</button>
<div class="a">
  <p>Hi @Name</p>
  <!-- c -->
</div>

@code {
    private int currentCount = 0;
    private void IncrementCount() => currentCount++;
}
"#;
    assert_eq!(
        Language::from_path(Path::new("Pages/Counter.razor")),
        Some(Language::Razor)
    );
    assert_eq!(
        Language::from_path(Path::new("Views/Home.cshtml")),
        Some(Language::Razor)
    );
    assert_eq!(Language::Razor.display_name(), "Razor");
    assert_eq!(Language::Razor.block_comment(), Some(("@*", "*@")));
    assert!(!Language::Razor.reports_syntax_errors());
    check(
        Language::Razor,
        source,
        &[
            ("@page", "@", 0, META),
            ("@page", "page", 0, META),
            ("\"/counter\"", "\"/counter\"", 0, STR),
            ("@using", "using", 0, META),
            ("System.Linq", "Linq", 0, TYPE),
            ("@inject", "ILogger", 0, TYPE),
            ("@* A", "@* A comment *@", 0, Some("comment")),
            ("<h1>", "<", 0, Some("tag.html")),
            ("<h1>", "h1", 0, Some("tagName.html")),
            ("<h1>Counter", "Counter", 0, None),
            ("role=", "role", 0, Some("attributeName.html")),
            ("\"status\"", "status", 0, Some("attributeValue.html")),
            ("count: @", "@", 0, META),
            ("count: @", "currentCount", 0, None),
            ("@if", "if", 0, META),
            ("> 3", "3", 0, NUM),
            ("<p>Many", "p", 0, Some("tagName.html")),
            ("@onclick", "@", 0, META),
            ("@onclick", "onclick", 0, Some("attributeName.html")),
            ("<!-- c", "<!-- c -->", 0, Some("comment")),
            ("@code", "code", 0, META),
            ("private int", "private", 0, KW),
            ("int currentCount", "currentCount", 0, FIELD),
            ("void IncrementCount", "IncrementCount", 0, CALL),
        ],
    );
    let tree = SyntaxTree::parse(Language::Razor, source).unwrap();
    assert!(!tree.tree().root_node().has_error());
    // A component's members are its symbols, with its markup's elements.
    let names: Vec<(String, SymbolKind)> = tree
        .symbols(source)
        .into_iter()
        .filter(|s| s.kind != SymbolKind::Tag)
        .map(|s| (s.signature, s.kind))
        .collect();
    assert_eq!(
        names,
        [
            ("currentCount: int".to_string(), SymbolKind::Field),
            ("IncrementCount(): void".to_string(), SymbolKind::Method),
        ]
    );
    assert!(tree
        .comments(source)
        .iter()
        .any(|r| &source[r.clone()] == "@* A comment *@"));
}

/// Enter in F#: one level in after a line that opens an offside block.
#[test]
fn enter_after_an_fsharp_head_goes_in() {
    let fs = |line: &str| after_line(Language::FSharp, line);
    for line in [
        "let f x =",
        "type Shape =",
        "    member this.Area() =",
        "    | Some x ->",
        "match x with",
        "if a then",
        "else",
        "for i in 1 .. 10 do",
        "try",
        "x <- ",
        "let f = function",
        "let g x = // a note",
        "let h x = (* a note *)",
        "    interface IDisposable with",
    ] {
        assert_eq!(fs(line), Step::Deeper, "{line:?}");
    }
    for line in [
        "let x = 1",
        "printfn \"a =\"",
        "if a <= b && c >=",
        "let s = \"open",
        "(* open",
        "x",
        "",
    ] {
        assert_eq!(fs(line), Step::Same, "{line:?}");
    }
    assert_eq!(
        after_line(Language::FSharpSignature, "type Shape ="),
        Step::Deeper
    );
    assert_eq!(after_line(Language::CSharp, "if (x)"), Step::Same);
}

/// The gutter's inheritance marks (`docs/csharp.md`, "The inheritance
/// marks"): which of a C# file's declarations a server is asked about, and
/// what each inheriting member reaches for.
#[test]
fn csharp_declarations_mark_their_relations() {
    use weep_syntax::relations::{super_via, type_at, Holder, SuperVia};
    const SHAPES: &str = r#"namespace Probe.Shapes;

public interface IShape<T> : IThing
{
    double Area();
    string Label { get; }
    string Describe() => "shape";
    int Sides { get => 4; }
    event Action? Opened, Closed;
    int this[int row, params int[] rest] { get; }
    static abstract int Count();
    static int Helper() => 0;
    private void Own() { }
    string IThing.Name => "x";
}

public abstract class Base : Probe.Shapes.IShape<int>, IDisposable
{
    public Base() { }
    ~Base() { }
    public abstract double Area();
    public virtual string Label { get; set; } = "";
    public virtual void Draw(int x, int y) { }
    public void Plain() { }
    void Internal() { }
    private int field;
    public sealed override string ToString() => "";
    public new int GetHashCode() => 0;
    int Probe.Shapes.IShape<int>.Sides => 1;
    event Action? IShape<int>.Closed { add { } remove { } }
    public static int Count() => 1;
    public static Base operator +(Base a, Base b) => a;
#if DEBUG
    public virtual event EventHandler? Moved;
#endif
    public sealed class Leaf : Base { public override double Area() => 1; }
}
public class Alone { public virtual void Run() { } public override string ToString() => ""; }
public partial class Part { public int Value => 1; }
public static class Tools { public static void Go() { } public interface INested { } }
public struct Dot : IShape<int> { double IShape<int>.Area() => 0; public string Label => ""; }
public record Wide(double Width) : IWide { protected virtual void P() { } }
public readonly record struct Thin(double Width) : IWide;
public record Loose(int X);
public enum Kind { One }
public delegate void Done(int x);
"#;
    assert_eq!(super_via(Language::CSharp), Some(SuperVia::Supertypes));
    assert_eq!(super_via(Language::FSharp), None);
    assert_eq!(super_via(Language::Razor), None);
    let tree = SyntaxTree::parse(Language::CSharp, SHAPES).unwrap();
    let all = tree.declarations(SHAPES);
    let seen: Vec<String> = all
        .iter()
        .map(|d| {
            assert_eq!(&SHAPES[d.name_range.clone()], d.name);
            let within = d.container.clone().map_or("-", |c| &SHAPES[c]);
            let body = if d.concrete { "body" } else { "none" };
            let mut told = format!("{:?} {within}.{} {body}", d.role, d.name);
            match &d.reach.holder {
                Holder::Any => {}
                holder => told.push_str(&format!(" {holder:?}")),
            }
            if d.parts {
                told.push_str(" parts");
            }
            if let Some(n) = d.reach.parameters {
                told.push_str(&format!(" {n}"));
            }
            told
        })
        .collect();
    assert_eq!(
        seen,
        [
            "Type -.IShape none",
            "Member IShape.Area none 0",
            "Member IShape.Label none",
            "Member IShape.Describe body 0",
            "Member IShape.Sides body",
            "Member IShape.Opened none",
            "Member IShape.Closed none",
            "Member IShape.this none 2",
            "Member IShape.Count none 0",
            // An interface's member written for the interface above it.
            "Inheriting IShape.Name body Named(\"IThing\")",
            "Type -.Base none",
            "Member Base.Area none 0",
            "Inheriting Base.Area none Interface 0",
            "Member Base.Label body",
            "Inheriting Base.Label body Interface",
            "Member Base.Draw body 2",
            "Inheriting Base.Draw body Interface 2",
            // Not virtual: an interface's perhaps, overridden by nobody.
            "Inheriting Base.Plain body Interface 0",
            "Inheriting Base.ToString body Class 0",
            "Inheriting Base.Sides body Named(\"IShape\")",
            "Inheriting Base.Closed body Named(\"IShape\")",
            "Inheriting Base.Count body Interface 0",
            "Member Base.Moved body",
            "Inheriting Base.Moved body Interface",
            "Type -.Leaf body",
            "Inheriting Leaf.Area body Class 0",
            "Type -.Alone body",
            "Member Alone.Run body 0",
            "Member Alone.ToString body 0",
            "Type -.Part body parts",
            "Inheriting Part.Value body Interface",
            "Type -.INested none",
            "Type -.Dot body",
            "Inheriting Dot.Area body Named(\"IShape\") 0",
            "Inheriting Dot.Label body Interface",
            "Type -.Wide body",
            "Inheriting Wide.Width body Interface",
            "Member Wide.P body 0",
            "Type -.Thin body",
            "Inheriting Thin.Width body Interface",
            "Type -.Loose body",
        ]
    );
    // The type around a place is the nested one, and a sealed one too.
    let leaf = SHAPES.find("Leaf").unwrap();
    assert_eq!(type_at(&all, leaf + 8).unwrap().name, "Leaf");
}

/// What a C# member implements or overrides, by its words.
#[test]
fn a_csharp_member_reaches_for_the_member_it_names() {
    use weep_syntax::relations::{Above, Holder, Reach};
    const TYPES: &str = "namespace N {
interface IShape { double Area(); string Label { get; } void Put(int a); void Put(int a, int b); }
interface IOther { double Area(); }
class Base : IShape {
    public virtual double Area() => 1;
    public string Label => \"\";
    public abstract void Put(int a, int b);
    public sealed override string ToString() => \"\";
}
record Wide(double Width);
}";
    let tree = SyntaxTree::parse(Language::CSharp, TYPES).unwrap();
    let ask = |ty: &str, name: &str, holder: Holder, parameters: Option<usize>| {
        let at = TYPES.find(ty).unwrap();
        let reach = Reach { holder, parameters };
        match tree.member_above(TYPES, at, name, &reach) {
            Above::Member(d) => {
                let line = TYPES[..d.name_range.start].matches('\n').count();
                format!("{line}:{} {}", &TYPES[d.name_range], d.concrete)
            }
            other => format!("{other:?}"),
        }
    };
    let named = |n: &str| Holder::Named(n.into());
    assert_eq!(
        ask("IShape", "Area", Holder::Interface, Some(0)),
        "1:Area false"
    );
    // `override` is never an interface's member.
    assert_eq!(ask("IShape", "Area", Holder::Class, Some(0)), "Nothing");
    assert_eq!(ask("Base", "Area", Holder::Class, Some(0)), "4:Area true");
    // An explicit implementation is the named interface's alone.
    assert_eq!(
        ask("IShape", "Area", named("IShape"), Some(0)),
        "1:Area false"
    );
    assert_eq!(ask("IOther", "Area", named("IShape"), Some(0)), "Nothing");
    assert_eq!(ask("Base", "Area", named("IShape"), Some(0)), "Nothing");
    // A base class that has the member ends the way to the interface above.
    assert_eq!(ask("Base", "Label", Holder::Interface, None), "Hidden");
    assert_eq!(ask("Wide", "Width", Holder::Interface, None), "Hidden");
    assert_eq!(ask("Base", "Volume", Holder::Interface, None), "Nothing");
    // Overloads by their count of parameters.
    assert_eq!(ask("Base", "Put", Holder::Class, Some(2)), "6:Put false");
    assert_eq!(ask("Base", "Put", Holder::Class, Some(1)), "Nothing");
    assert_eq!(
        ask("IShape", "Put", Holder::Interface, Some(1)),
        "1:Put false"
    );
    assert_eq!(ask("IShape", "Put", Holder::Interface, Some(3)), "Nothing");
    // A sealed member is overridden by nobody.
    assert_eq!(ask("Base", "ToString", Holder::Class, Some(0)), "Nothing");
    // Another language's member is found by its name alone.
    let ts = "interface A { area(): number }";
    let tree = SyntaxTree::parse(Language::TypeScript, ts).unwrap();
    let above = tree.member_above(ts, 10, "area", &Reach::default());
    assert!(matches!(above, Above::Member(_)));
}
