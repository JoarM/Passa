using System.Runtime.InteropServices;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.Windows.AppLifecycle;

namespace Passa.App;

/// <summary>
/// Passa runs once per user: one core, one identity and one tray icon. A
/// second launch (Start menu, a notification) hands its activation to the
/// running instance, which brings its window forward, and then exits.
/// </summary>
public static partial class Program
{
    /// <summary>Started by Explorer for "Send with Passa": start in the tray, without the window.</summary>
    public static bool StartHidden { get; private set; }

    [STAThread]
    static int Main(string[] args)
    {
        StartHidden = args.Any(a => a.Equals("-Embedding", StringComparison.OrdinalIgnoreCase));
        WinRT.ComWrappersSupport.InitializeComWrappers();
        if (RedirectToRunningInstance())
        {
            return 0;
        }
        Application.Start(_ =>
        {
            var context = new DispatcherQueueSynchronizationContext(DispatcherQueue.GetForCurrentThread());
            SynchronizationContext.SetSynchronizationContext(context);
            new App();
        });
        return 0;
    }

    static bool RedirectToRunningInstance()
    {
        var main = AppInstance.FindOrRegisterForKey("passa-main");
        if (main.IsCurrent)
        {
            main.Activated += (_, e) => App.Instance?.OnActivatedAgain(e);
            return false;
        }
        // Let the running instance take the foreground when it shows its window.
        AllowSetForegroundWindow(main.ProcessId);
        var activation = AppInstance.GetCurrent().GetActivatedEventArgs();
        // Redirect off the UI thread, so the STA thread isn't blocked on itself.
        Task.Run(() => main.RedirectActivationToAsync(activation).AsTask().Wait()).Wait();
        return true;
    }

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool AllowSetForegroundWindow(uint processId);
}
