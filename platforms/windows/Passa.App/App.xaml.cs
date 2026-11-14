using System.ComponentModel;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.Windows.AppLifecycle;
using Passa.Core;
using Passa.Windows;
using global::Windows.Networking.Connectivity;

namespace Passa.App;

public partial class App : Application
{
    MainWindow? window;
    MainViewModel? model;
    TrayIcon? tray;
    Notifier? notifier;
    DispatcherQueue? dispatcher;
    AppState state = new();
    bool quitting;

    public App()
    {
        Instance = this;
        InitializeComponent();
    }

    /// <summary>The running app, for activations that arrive on other threads.</summary>
    public static App? Instance { get; private set; }

    /// <summary>Settings, the trust store and the key live here (unpackaged).</summary>
    public static string DataFolder { get; } =
        Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Passa");

    /// <summary>Runs on the UI thread.</summary>
    public void Post(Action action) => dispatcher?.TryEnqueue(() => action());

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        dispatcher = DispatcherQueue.GetForCurrentThread();
        state = AppState.Load(DataFolder);
        var config = new CoreConfig(
            DataDir: DataFolder,
            DefaultDeviceName: DeviceInfo.ComputerName(),
            DeviceType: DeviceInfo.Type(),
            Os: "windows",
            AppVersion: typeof(App).Assembly.GetName().Version?.ToString(3) ?? "0.0.0",
            Discovery: DiscoveryMode.Network,
            BindAddress: null,
            Port: null,
            DefaultReceiveFolder: Path.Combine(DeviceInfo.DownloadsFolder(), "Passa"));
        try
        {
            model = new MainViewModel(new DispatcherUiThread(dispatcher), config, new DpapiSecretStore(Path.Combine(DataFolder, "secrets")));
            model.Start();
        }
        catch (CoreException e)
        {
            window = MainWindow.Failed($"Passa couldn't start: {e.Message}");
            window.Activate();
            return;
        }

        window = new MainWindow(model, firstRun: !state.FirstRunDone);
        window.HideRequested += HideToTray;

        notifier = new Notifier(model, () => window.IsShown, transfer => ShowWindow(transfer));

        tray = new TrayIcon();
        tray.OpenRequested += () => ShowWindow(null);
        tray.SendRequested += () => ShowWindow(null);
        tray.ReceivingToggled += on => model.Receiving = on;
        tray.QuitRequested += Quit;
        model.PropertyChanged += Model_PropertyChanged;
        UpdateTray();

        // Joining Wi-Fi or changing address: rediscover, and recheck for a Public network.
        NetworkInformation.NetworkStatusChanged += _ => Post(() => model.NetworkChanged());

        // "Send with Passa" in Explorer (packaged only): pick a device for these files.
        ExplorerCommand.Invoked += paths =>
        {
            ShowWindow(null);
            window.Dialogs.ShowSendPicker(paths);
        };
        ExplorerCommand.Register();

        // Started by Explorer: stay in the tray until something asks for the window.
        if (!Program.StartHidden)
        {
            window.Activate();
        }
    }

    /// <summary>Another launch of Passa (Start menu, a second double-click): show the window.</summary>
    public void OnActivatedAgain(AppActivationArguments args) => Post(() => ShowWindow(null));

    void ShowWindow(string? offerTransfer)
    {
        if (window == null || quitting)
        {
            return;
        }
        window.ShowAndActivate();
        window.Dialogs.ShowWaitingOffers(offerTransfer);
    }

    /// <summary>Closing the window keeps Passa running in the tray, so it can still receive.</summary>
    void HideToTray()
    {
        window?.HideWindow();
        if (!state.TrayTipShown)
        {
            state.TrayTipShown = true;
            state.Save(DataFolder);
            notifier?.ShowTip("Passa is still running",
                "It keeps receiving files in the background. Find it in the notification area, or quit it there.");
        }
    }

    public void FirstRunDone()
    {
        state.FirstRunDone = true;
        state.Save(DataFolder);
    }

    void Model_PropertyChanged(object? sender, PropertyChangedEventArgs e)
    {
        if (e.PropertyName is nameof(MainViewModel.Receiving) or nameof(MainViewModel.HasActiveTransfers) or nameof(MainViewModel.ThisDeviceName))
        {
            UpdateTray();
        }
    }

    void UpdateTray()
    {
        if (tray == null || model == null)
        {
            return;
        }
        var trayState = !model.Receiving ? TrayState.Off : model.HasActiveTransfers ? TrayState.Active : TrayState.On;
        var tooltip = trayState switch
        {
            TrayState.Off => "Passa · Receiving is off",
            TrayState.Active => "Passa · Transferring files",
            _ => $"Passa · Receiving as {model.ThisDeviceName}",
        };
        tray.Update(trayState, tooltip, model.Receiving);
    }

    void Quit()
    {
        quitting = true;
        ExplorerCommand.Unregister();
        notifier?.Dispose();
        tray?.Dispose();
        model?.Dispose();
        window?.CloseForGood();
        Exit();
    }
}

/// <summary>Moves the core's events onto the UI thread.</summary>
sealed class DispatcherUiThread(DispatcherQueue queue) : IUiThread
{
    public void Post(Action action) => queue.TryEnqueue(() => action());
}
