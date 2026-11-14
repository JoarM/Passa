using System.Runtime.InteropServices;
using System.Runtime.InteropServices.Marshalling;

namespace Passa.App;

/// <summary>
/// "Send with Passa" in Explorer's right-click menu (design canvas:
/// "Windows: Send with Passa from Explorer"). The package manifest
/// registers this class as an out-of-process COM server in Passa.exe.
/// While Passa runs, it serves the class itself; if it isn't running,
/// Explorer starts it with -Embedding and it starts hidden in the tray.
/// Out of process, so Explorer never loads .NET.
/// </summary>
public static partial class ExplorerCommand
{
    /// <summary>Must match the Class Id in Package.appxmanifest.</summary>
    public static readonly Guid ClassId = new("7D56817C-7954-447C-8A9E-DB5FDC60FD53");

    static uint cookie;
    static readonly StrategyBasedComWrappers Wrappers = new();

    /// <summary>The user chose "Send with Passa" on these paths (called on the UI thread).</summary>
    public static event Action<IReadOnlyList<string>>? Invoked;

    /// <summary>Serves the class while Passa runs. Harmless when unpackaged (nothing asks for it).</summary>
    public static void Register()
    {
        var factory = Wrappers.GetOrCreateComInterfaceForObject(new Factory(), CreateComInterfaceFlags.None);
        try
        {
            var id = ClassId;
            CoRegisterClassObject(in id, factory, ClsctxLocalServer, RegclsMultipleUse, out cookie);
        }
        finally
        {
            Marshal.Release(factory);
        }
    }

    public static void Unregister()
    {
        if (cookie != 0)
        {
            CoRevokeClassObject(cookie);
            cookie = 0;
        }
    }

    static List<string> Paths(nint itemArray)
    {
        var paths = new List<string>();
        if (itemArray == 0)
        {
            return paths;
        }
        var items = (IShellItemArray)Wrappers.GetOrCreateObjectForComInstance(itemArray, CreateObjectFlags.UniqueInstance);
        items.GetCount(out var count);
        for (uint i = 0; i < count; i++)
        {
            items.GetItemAt(i, out var item);
            item.GetDisplayName(SigdnFileSysPath, out var path);
            if (!string.IsNullOrEmpty(path))
            {
                paths.Add(path);
            }
        }
        return paths;
    }

    [GeneratedComClass]
    sealed partial class Command : IExplorerCommand
    {
        public int GetTitle(nint items, out string? name)
        {
            name = "Send with Passa";
            return 0;
        }

        public int GetIcon(nint items, out string? icon)
        {
            icon = Path.Combine(AppContext.BaseDirectory, "Assets", "Passa.ico") + ",0";
            return 0;
        }

        public int GetToolTip(nint items, out string? tip)
        {
            tip = null;
            return ENotImpl;
        }

        public int GetCanonicalName(out Guid name)
        {
            name = ClassId;
            return 0;
        }

        public int GetState(nint items, int okToBeSlow, out uint state)
        {
            state = 0; // ECS_ENABLED
            return 0;
        }

        public int Invoke(nint items, nint bindContext)
        {
            try
            {
                var paths = Paths(items);
                if (paths.Count > 0)
                {
                    App.Instance?.Post(() => Invoked?.Invoke(paths));
                }
                return 0;
            }
            catch (Exception e)
            {
                return e.HResult;
            }
        }

        public int GetFlags(out uint flags)
        {
            flags = 0; // ECF_DEFAULT
            return 0;
        }

        public int EnumSubCommands(out nint commands)
        {
            commands = 0;
            return ENotImpl;
        }
    }

    [GeneratedComClass]
    sealed partial class Factory : IClassFactory
    {
        public int CreateInstance(nint outer, in Guid interfaceId, out nint instance)
        {
            instance = 0;
            if (outer != 0)
            {
                return ClassENoAggregation;
            }
            var unknown = Wrappers.GetOrCreateComInterfaceForObject(new Command(), CreateComInterfaceFlags.None);
            try
            {
                var id = interfaceId;
                return Marshal.QueryInterface(unknown, in id, out instance);
            }
            finally
            {
                Marshal.Release(unknown);
            }
        }

        public int LockServer(int lockIt) => 0;
    }

    // COM interfaces, in vtable order (shobjidl_core.h, unknwn.h).

    [GeneratedComInterface(StringMarshalling = StringMarshalling.Utf16)]
    [Guid("a08ce4d0-fa25-44ab-b57c-c7b1c323e0b9")]
    internal partial interface IExplorerCommand
    {
        [PreserveSig] int GetTitle(nint items, out string? name);
        [PreserveSig] int GetIcon(nint items, out string? icon);
        [PreserveSig] int GetToolTip(nint items, out string? tip);
        [PreserveSig] int GetCanonicalName(out Guid name);
        [PreserveSig] int GetState(nint items, int okToBeSlow, out uint state);
        [PreserveSig] int Invoke(nint items, nint bindContext);
        [PreserveSig] int GetFlags(out uint flags);
        [PreserveSig] int EnumSubCommands(out nint commands);
    }

    [GeneratedComInterface]
    [Guid("00000001-0000-0000-C000-000000000046")]
    internal partial interface IClassFactory
    {
        [PreserveSig] int CreateInstance(nint outer, in Guid interfaceId, out nint instance);
        [PreserveSig] int LockServer(int lockIt);
    }

    [GeneratedComInterface(StringMarshalling = StringMarshalling.Utf16)]
    [Guid("b63ea76d-1f85-456f-a19c-48159efa858b")]
    internal partial interface IShellItemArray
    {
        void BindToHandler(nint bindContext, in Guid handler, in Guid interfaceId, out nint result);
        void GetPropertyStore(int flags, in Guid interfaceId, out nint result);
        void GetPropertyDescriptionList(nint key, in Guid interfaceId, out nint result);
        void GetAttributes(int flags, uint mask, out uint attributes);
        void GetCount(out uint count);
        void GetItemAt(uint index, out IShellItem item);
        void EnumItems(out nint items);
    }

    [GeneratedComInterface(StringMarshalling = StringMarshalling.Utf16)]
    [Guid("43826d1e-e718-42ee-bc55-a1e261c37bfe")]
    internal partial interface IShellItem
    {
        void BindToHandler(nint bindContext, in Guid handler, in Guid interfaceId, out nint result);
        void GetParent(out IShellItem parent);
        void GetDisplayName(uint form, out string name);
        void GetAttributes(uint mask, out uint attributes);
        void Compare(IShellItem other, uint hint, out int order);
    }

    const uint SigdnFileSysPath = 0x80058000;
    const uint ClsctxLocalServer = 4;
    const uint RegclsMultipleUse = 1;
    const int ENotImpl = unchecked((int)0x80004001);
    const int ClassENoAggregation = unchecked((int)0x80040110);

    [LibraryImport("ole32.dll")]
    private static partial int CoRegisterClassObject(in Guid classId, nint unknown, uint context, uint flags, out uint cookie);

    [LibraryImport("ole32.dll")]
    private static partial int CoRevokeClassObject(uint cookie);
}
