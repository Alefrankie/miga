using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.Runtime.InteropServices;

public static class MigaRecycle
{
    public sealed class Progress
    {
        public uint Total { get; private set; }
        public uint Done { get; private set; }
        public int Completed { get; private set; }

        internal Progress(uint total, uint done, int completed)
        {
            Total = total;
            Done = done;
            Completed = completed;
        }
    }

    [ComImport, Guid("43826D1E-E718-42EE-BC55-A1E261C37BFE"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IShellItem {}

    [ComImport, Guid("947AAB5F-0A5C-4C13-B4D6-4BF7836FC9F8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IFileOperation
    {
        void Advise(IProgressSink sink, out uint cookie);
        void Unadvise(uint cookie);
        void SetOperationFlags(uint flags);
        void SetProgressMessage(IntPtr message);
        void SetProgressDialog(IntPtr dialog);
        void SetProperties(IntPtr properties);
        void SetOwnerWindow(IntPtr owner);
        void ApplyPropertiesToItem(IntPtr item);
        void ApplyPropertiesToItems(IntPtr items);
        void RenameItem(IntPtr item, IntPtr name, IntPtr sink);
        void RenameItems(IntPtr items, IntPtr name);
        void MoveItem(IntPtr item, IntPtr destination, IntPtr name, IntPtr sink);
        void MoveItems(IntPtr items, IntPtr destination);
        void CopyItem(IntPtr item, IntPtr destination, IntPtr name, IntPtr sink);
        void CopyItems(IntPtr items, IntPtr destination);
        void DeleteItem(IShellItem item, IProgressSink sink);
        void DeleteItems(IntPtr items);
        void NewItem(IntPtr destination, uint attributes, IntPtr name, IntPtr template, IntPtr sink);
        void PerformOperations();
        void GetAnyOperationsAborted([MarshalAs(UnmanagedType.Bool)] out bool aborted);
    }

    [Guid("04B0F1A7-9490-44BC-96E1-4296A31252E2"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    public interface IProgressSink
    {
        void StartOperations();
        void FinishOperations(int result);
        void PreRenameItem(uint flags, IntPtr item, IntPtr name);
        void PostRenameItem(uint flags, IntPtr item, IntPtr name, int result, IntPtr created);
        void PreMoveItem(uint flags, IntPtr item, IntPtr destination, IntPtr name);
        void PostMoveItem(uint flags, IntPtr item, IntPtr destination, IntPtr name, int result, IntPtr created);
        void PreCopyItem(uint flags, IntPtr item, IntPtr destination, IntPtr name);
        void PostCopyItem(uint flags, IntPtr item, IntPtr destination, IntPtr name, int result, IntPtr created);
        void PreDeleteItem(uint flags, IntPtr item);
        void PostDeleteItem(uint flags, IntPtr item, int result, IntPtr created);
        void PreNewItem(uint flags, IntPtr destination, IntPtr name);
        void PostNewItem(uint flags, IntPtr destination, IntPtr name, IntPtr template, uint attributes, int result, IntPtr created);
        void UpdateProgress(uint total, uint done);
        void ResetTimer();
        void PauseTimer();
        void ResumeTimer();
    }

    [ComVisible(true), ClassInterface(ClassInterfaceType.None)]
    public sealed class Sink : IProgressSink
    {
        internal string Path;
        internal List<string> Moved;
        internal ConcurrentQueue<object> Events;
        internal uint Total, Done;

        public void StartOperations() {}
        public void FinishOperations(int result) {}
        public void PreRenameItem(uint flags, IntPtr item, IntPtr name) {}
        public void PostRenameItem(uint flags, IntPtr item, IntPtr name, int result, IntPtr created) {}
        public void PreMoveItem(uint flags, IntPtr item, IntPtr destination, IntPtr name) {}
        public void PostMoveItem(uint flags, IntPtr item, IntPtr destination, IntPtr name, int result, IntPtr created) {}
        public void PreCopyItem(uint flags, IntPtr item, IntPtr destination, IntPtr name) {}
        public void PostCopyItem(uint flags, IntPtr item, IntPtr destination, IntPtr name, int result, IntPtr created) {}
        public void PreDeleteItem(uint flags, IntPtr item) {}
        public void PostDeleteItem(uint flags, IntPtr item, int result, IntPtr created)
        {
            if (Path != null && result >= 0 && created != IntPtr.Zero)
            {
                Moved.Add(Path);
                Events.Enqueue(new Progress(0, 0, Moved.Count));
            }
        }
        public void PreNewItem(uint flags, IntPtr destination, IntPtr name) {}
        public void PostNewItem(uint flags, IntPtr destination, IntPtr name, IntPtr template, uint attributes, int result, IntPtr created) {}
        public void UpdateProgress(uint total, uint done)
        {
            if (Path == null && total != 0 && (Total != total || Done != done))
            {
                Total = total;
                Done = done;
                Events.Enqueue(new Progress(total, done, Moved.Count));
            }
        }
        public void ResetTimer() {}
        public void PauseTimer() {}
        public void ResumeTimer() {}
    }

    [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = false)]
    private static extern void SHCreateItemFromParsingName(string path, IntPtr bind, ref Guid iid, out IShellItem item);

    public static string[] Move(string[] paths, IntPtr owner, ConcurrentQueue<object> events)
    {
        var clsid = new Guid("3AD05575-8857-4850-9277-11B85BDB8E09");
        var operation = (IFileOperation)Activator.CreateInstance(Type.GetTypeFromCLSID(clsid));
        var moved = new List<string>();
        var sinks = new List<Sink>();
        var items = new List<IShellItem>();
        uint cookie = 0;
        bool advised = false;
        try
        {
            const uint silentProgress = 0x0004;
            const uint allowUndo = 0x0040;
            const uint warnForPermanentDelete = 0x4000;
            const uint recycleOnDelete = 0x00080000;
            operation.SetOperationFlags(silentProgress | allowUndo | warnForPermanentDelete | recycleOnDelete);
            operation.SetOwnerWindow(owner);
            operation.Advise(new Sink { Moved = moved, Events = events }, out cookie);
            advised = true;
            Guid iid = typeof(IShellItem).GUID;
            foreach (string path in paths)
            {
                IShellItem item;
                SHCreateItemFromParsingName(path, IntPtr.Zero, ref iid, out item);
                items.Add(item);
                var sink = new Sink { Path = path, Moved = moved, Events = events };
                sinks.Add(sink);
                operation.DeleteItem(item, sink);
            }
            try { operation.PerformOperations(); }
            catch (COMException) { if (moved.Count == 0) throw; }
            return moved.ToArray();
        }
        finally
        {
            if (advised) operation.Unadvise(cookie);
            foreach (IShellItem item in items) Marshal.ReleaseComObject(item);
            Marshal.ReleaseComObject(operation);
            GC.KeepAlive(sinks);
        }
    }
}
