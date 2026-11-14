using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Passa.Core;
using Passa.Windows;

namespace Passa.App;

public partial class App : Application
{
    MainWindow? window;
    MainViewModel? model;

    public App()
    {
        InitializeComponent();
    }

    /// <summary>Settings, the trust store and the key live here (unpackaged).</summary>
    public static string DataFolder { get; } =
        Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Passa");

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        var ui = new DispatcherUiThread(DispatcherQueue.GetForCurrentThread());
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
            model = new MainViewModel(ui, config, new DpapiSecretStore(Path.Combine(DataFolder, "secrets")));
            model.Start();
            window = new MainWindow(model);
        }
        catch (CoreException e)
        {
            window = MainWindow.Failed($"Passa couldn't start: {e.Message}");
        }
        window.Closed += (_, _) => model?.Dispose();
        window.Activate();
    }
}

/// <summary>Moves the core's events onto the UI thread.</summary>
sealed class DispatcherUiThread(DispatcherQueue queue) : IUiThread
{
    public void Post(Action action) => queue.TryEnqueue(() => action());
}
