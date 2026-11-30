using System;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;

// Asks Windows for the same thumbnail the File Explorer shows: a page of a PDF, a frame of
// a video, or the file type's icon when there is no thumbnail. Keeps the alpha channel,
// which the usual HBITMAP conversions drop.
public static class MigaThumbnail {
    [ComImport, Guid("bcc18b79-ba16-442f-80c4-8a59c30c463b"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IShellItemImageFactory {
        [PreserveSig] int GetImage(SIZE size, int flags, out IntPtr bitmap);
    }
    [StructLayout(LayoutKind.Sequential)] struct SIZE { public int cx, cy; }
    [StructLayout(LayoutKind.Sequential)] struct BITMAP { public int type, width, height, widthBytes; public ushort planes, bitsPixel; public IntPtr bits; }
    [StructLayout(LayoutKind.Sequential)] struct BITMAPINFOHEADER {
        public int size, width, height; public short planes, bitCount; public int compression, sizeImage, xPels, yPels, clrUsed, clrImportant;
    }
    [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = false)]
    static extern void SHCreateItemFromParsingName(string path, IntPtr bind, [MarshalAs(UnmanagedType.LPStruct)] Guid riid, [MarshalAs(UnmanagedType.Interface)] out IShellItemImageFactory item);
    [DllImport("gdi32.dll")] static extern int GetObject(IntPtr h, int size, out BITMAP bitmap);
    [DllImport("gdi32.dll")] static extern int GetDIBits(IntPtr dc, IntPtr bitmap, uint start, uint lines, byte[] bits, ref BITMAPINFOHEADER info, uint usage);
    [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr h);
    [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr window);
    [DllImport("user32.dll")] static extern int ReleaseDC(IntPtr window, IntPtr dc);

    const int BiggerSizeOk = 0x1, IconOnly = 0x4, ThumbnailOnly = 0x8;

    // iconOnly: the type icon. Otherwise only a real thumbnail (page, frame, picture), or null.
    public static BitmapSource Get(string path, int size, bool iconOnly) {
        IShellItemImageFactory factory;
        SHCreateItemFromParsingName(path, IntPtr.Zero, typeof(IShellItemImageFactory).GUID, out factory);
        IntPtr handle;
        int hr = factory.GetImage(new SIZE { cx = size, cy = size }, BiggerSizeOk | (iconOnly ? IconOnly : ThumbnailOnly), out handle);
        Marshal.ReleaseComObject(factory);
        if (hr != 0 || handle == IntPtr.Zero) return null;
        try {
            BITMAP info;
            GetObject(handle, Marshal.SizeOf(typeof(BITMAP)), out info);
            var header = new BITMAPINFOHEADER { size = Marshal.SizeOf(typeof(BITMAPINFOHEADER)), width = info.width, height = -info.height, planes = 1, bitCount = 32 };
            var pixels = new byte[info.width * info.height * 4];
            IntPtr dc = GetDC(IntPtr.Zero);
            try { GetDIBits(dc, handle, 0, (uint)info.height, pixels, ref header, 0); } finally { ReleaseDC(IntPtr.Zero, dc); }
            bool anyAlpha = false;
            for (int i = 3; i < pixels.Length; i += 4) if (pixels[i] != 0) { anyAlpha = true; break; }
            var format = anyAlpha ? PixelFormats.Pbgra32 : PixelFormats.Bgr32;
            var image = BitmapSource.Create(info.width, info.height, 96, 96, format, null, pixels, info.width * 4);
            image.Freeze();
            return image;
        } finally { DeleteObject(handle); }
    }
}
