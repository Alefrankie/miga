using System;
using System.Runtime.InteropServices;

public static class MigaTaskbar
{
    [StructLayout(LayoutKind.Sequential)]
    private struct PropertyKey
    {
        public Guid Format;
        public uint Id;
    }

    [StructLayout(LayoutKind.Explicit, Size = 24)]
    private struct PropertyValue
    {
        [FieldOffset(0)] public ushort Type;
        [FieldOffset(8)] public IntPtr Text;
    }

    [ComImport, Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99")]
    [InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IPropertyStore
    {
        void GetCount(out uint count);
        void GetAt(uint index, out PropertyKey key);
        void GetValue(ref PropertyKey key, out PropertyValue value);
        void SetValue(ref PropertyKey key, ref PropertyValue value);
    }

    [DllImport("shell32.dll", PreserveSig = false)]
    private static extern void SHGetPropertyStoreForWindow(
        IntPtr window, ref Guid iid, [MarshalAs(UnmanagedType.Interface)] out IPropertyStore store);

    [DllImport("ole32.dll")]
    private static extern int PropVariantClear(ref PropertyValue value);

    [DllImport("dwmapi.dll")]
    private static extern int DwmSetWindowAttribute(IntPtr window, int attribute, ref int value, int size);

    public static void ThemeCaption(IntPtr window, bool dark, int background, int foreground)
    {
        int enabled = dark ? 1 : 0;
        DwmSetWindowAttribute(window, 20, ref enabled, sizeof(int));
        DwmSetWindowAttribute(window, 35, ref background, sizeof(int));
        DwmSetWindowAttribute(window, 36, ref foreground, sizeof(int));
    }

    public static void Attach(IntPtr window, string executable)
    {
        Guid iid = typeof(IPropertyStore).GUID;
        IPropertyStore store;
        SHGetPropertyStoreForWindow(window, ref iid, out store);
        try
        {
            Set(store, 2, "\"" + executable + "\"");
            Set(store, 3, executable + ",-1");
            Set(store, 4, "@" + executable + ",-101");
            // Set the identity last so the taskbar reads the relaunch properties together.
            Set(store, 5, "Miga.SpaceExplorer");
        }
        finally { Marshal.ReleaseComObject(store); }
    }

    public static string ReadIcon(IntPtr window)
    {
        Guid iid = typeof(IPropertyStore).GUID;
        IPropertyStore store;
        SHGetPropertyStoreForWindow(window, ref iid, out store);
        try
        {
            var key = Key(3);
            PropertyValue value;
            store.GetValue(ref key, out value);
            try { return value.Type == 31 ? Marshal.PtrToStringUni(value.Text) : null; }
            finally { PropVariantClear(ref value); }
        }
        finally { Marshal.ReleaseComObject(store); }
    }

    private static PropertyKey Key(uint id)
    {
        return new PropertyKey { Format = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"), Id = id };
    }

    private static void Set(IPropertyStore store, uint id, string text)
    {
        var key = Key(id);
        var value = new PropertyValue { Type = 31, Text = Marshal.StringToCoTaskMemUni(text) };
        try { store.SetValue(ref key, ref value); }
        finally { PropVariantClear(ref value); }
    }
}
