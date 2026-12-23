// What every window of the trial made with .NET does the same: writes down
// what happens to it, and counts what would disturb the user (as
// `counted.rs` does, which says why).
using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;

static class Book
{
    static StreamWriter file;
    static readonly List<Delegate> kept = new List<Delegate>();

    public static void Begin(string path)
    {
        file = new StreamWriter(new FileStream(path, FileMode.Create, FileAccess.Write, FileShare.ReadWrite));
        file.AutoFlush = true;
        Replace("SetForegroundWindow", new One(delegate(IntPtr a) { Note("!asks for the front"); return 0; }));
        Replace("SwitchToThisWindow", new Two(delegate(IntPtr a, int b) { Note("!switches to a window"); return 0; }));
        Replace("SendInput", new Three(delegate(int a, IntPtr b, int c) { Note("!uses the pointer or the keyboard"); return 0; }));
        Replace("SetCursorPos", new Pair(delegate(int a, int b) { Note("!moves the pointer"); return 0; }));
        Replace("OpenClipboard", new One(delegate(IntPtr a) { Note("!opens the clipboard"); return 0; }));
    }

    public static void Note(string what)
    {
        lock (kept) file.WriteLine(what.Replace("\r\n", "⏎").Replace("\r", "⏎").Replace("\n", "⏎"));
    }

    delegate int One(IntPtr a);
    delegate int Two(IntPtr a, int b);
    delegate int Three(int a, IntPtr b, int c);
    delegate int Pair(int a, int b);

    [DllImport("kernel32", CharSet = CharSet.Unicode)] static extern IntPtr LoadLibraryW(string name);
    [DllImport("kernel32", CharSet = CharSet.Ansi)] static extern IntPtr GetProcAddress(IntPtr module, string name);
    [DllImport("kernel32")] static extern bool VirtualProtect(IntPtr at, UIntPtr size, uint how, out uint before);

    static void Replace(string name, Delegate with)
    {
        kept.Add(with);
        IntPtr at = GetProcAddress(LoadLibraryW("user32.dll"), name);
        uint before;
        VirtualProtect(at, (UIntPtr)12, 0x40, out before);
        byte[] code = { 0x48, 0xb8, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xe0 };
        BitConverter.GetBytes(Marshal.GetFunctionPointerForDelegate(with).ToInt64()).CopyTo(code, 2);
        Marshal.Copy(code, 0, at, code.Length);
        VirtualProtect(at, (UIntPtr)12, before, out before);
    }
}
