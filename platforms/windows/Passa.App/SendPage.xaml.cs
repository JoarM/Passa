using System.ComponentModel;
using System.Diagnostics;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Navigation;
using Passa.Windows;
using global::Windows.ApplicationModel.DataTransfer;
using global::Windows.Storage;
using global::Windows.Storage.Pickers;

namespace Passa.App;

public sealed partial class SendPage : Page
{
    MainWindow window = null!;
    List<string> pending = [];

    public SendPage()
    {
        InitializeComponent();
    }

    public MainViewModel Model { get; private set; } = null!;

    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        window = (MainWindow)e.Parameter;
        Model = window.Model;
        Model.PropertyChanged += Model_PropertyChanged;
        ShowError(Model.LastError);
        base.OnNavigatedTo(e);
    }

    protected override void OnNavigatedFrom(NavigationEventArgs e)
    {
        Model.PropertyChanged -= Model_PropertyChanged;
        base.OnNavigatedFrom(e);
    }

    void Model_PropertyChanged(object? sender, PropertyChangedEventArgs e)
    {
        if (e.PropertyName == nameof(MainViewModel.LastError))
        {
            ShowError(Model.LastError);
        }
    }

    void ShowError(string? message)
    {
        ErrorBar.Message = message ?? "";
        ErrorBar.IsOpen = message != null;
    }

    void ErrorBar_Closed(InfoBar sender, InfoBarClosedEventArgs args) => Model.LastError = null;

    // Choosing files first, then a device.

    async void ChooseFiles_Click(object sender, RoutedEventArgs e)
    {
        var files = await PickFiles();
        if (files.Count > 0)
        {
            SetPending(files);
        }
    }

    async void ChooseFolder_Click(object sender, RoutedEventArgs e)
    {
        var picker = new FolderPicker();
        picker.FileTypeFilter.Add("*");
        WinRT.Interop.InitializeWithWindow.Initialize(picker, window.Handle);
        if (await picker.PickSingleFolderAsync() is { } folder)
        {
            SetPending([folder.Path]);
        }
    }

    void SetPending(List<string> paths)
    {
        pending = paths;
        PendingBar.Message = paths.Count == 1
            ? $"{Path.GetFileName(paths[0].TrimEnd('\\'))} is ready. Pick a device to send it to."
            : $"{paths.Count} items are ready. Pick a device to send them to.";
        PendingBar.IsOpen = true;
    }

    void ClearPending_Click(object sender, RoutedEventArgs e)
    {
        pending = [];
        PendingBar.IsOpen = false;
    }

    async Task<List<string>> PickFiles()
    {
        var picker = new FileOpenPicker();
        picker.FileTypeFilter.Add("*");
        WinRT.Interop.InitializeWithWindow.Initialize(picker, window.Handle);
        var files = await picker.PickMultipleFilesAsync();
        return files.Select(f => f.Path).ToList();
    }

    /// <summary>Clicking a tile sends what's ready, or asks for files first.</summary>
    async void Device_Click(object sender, ItemClickEventArgs e)
    {
        var device = (DeviceItem)e.ClickedItem;
        var paths = pending.Count > 0 ? pending : await PickFiles();
        if (paths.Count > 0 && Model.Send(device, paths))
        {
            pending = [];
            PendingBar.IsOpen = false;
        }
    }

    // Drag and drop onto a device tile.

    void Tile_DragEnter(object sender, DragEventArgs e)
    {
        if (e.DataView.Contains(StandardDataFormats.StorageItems) && sender is Border tile)
        {
            tile.BorderBrush = (Brush)Application.Current.Resources["EmberBrush"];
            tile.BorderThickness = new Thickness(2);
            tile.Background = (Brush)Application.Current.Resources["DropTargetBrush"];
        }
    }

    void Tile_DragOver(object sender, DragEventArgs e)
    {
        if (e.DataView.Contains(StandardDataFormats.StorageItems) && sender is Border { DataContext: DeviceItem device })
        {
            e.AcceptedOperation = DataPackageOperation.Copy;
            e.DragUIOverride.Caption = $"Send to {device.Name}";
        }
    }

    void Tile_DragLeave(object sender, DragEventArgs e) => ResetTile(sender);

    async void Tile_Drop(object sender, DragEventArgs e)
    {
        ResetTile(sender);
        if (sender is not Border { DataContext: DeviceItem device } || !e.DataView.Contains(StandardDataFormats.StorageItems))
        {
            return;
        }
        var deferral = e.GetDeferral();
        try
        {
            var items = await e.DataView.GetStorageItemsAsync();
            var paths = items.Select(i => i.Path).Where(p => !string.IsNullOrEmpty(p)).ToList();
            Model.Send(device, paths);
        }
        finally
        {
            deferral.Complete();
        }
    }

    static void ResetTile(object sender)
    {
        if (sender is Border tile)
        {
            tile.BorderBrush = (Brush)Application.Current.Resources["CardStrokeColorDefaultBrush"];
            tile.BorderThickness = new Thickness(1);
            tile.Background = (Brush)Application.Current.Resources["CardBackgroundFillColorDefaultBrush"];
        }
    }

    // Transfer cards.

    void Cancel_Click(object sender, RoutedEventArgs e)
    {
        if (((FrameworkElement)sender).Tag is TransferItem item)
        {
            Model.Cancel(item);
        }
    }

    void FollowUp_Click(object sender, RoutedEventArgs e)
    {
        if (((FrameworkElement)sender).Tag is not TransferItem item)
        {
            return;
        }
        switch (item.FollowUp)
        {
            case FollowUp.OpenFolder when Model.ReceiveFolder is { } folder:
                Process.Start(new ProcessStartInfo("explorer.exe", $"\"{folder}\"") { UseShellExecute = true });
                break;
            case FollowUp.TryAgain:
                Model.Retry(item);
                break;
            case FollowUp.FirewallHelp:
                window.Dialogs.ShowFirewallHelp(item.DeviceName);
                break;
        }
    }

    void Settings_Click(object sender, RoutedEventArgs e) => window.ShowSettings();

    async void NetworkSettings_Click(object sender, RoutedEventArgs e) => await Dialogs.OpenNetworkSettings();

    void ShowQr_Click(object sender, RoutedEventArgs e) => window.Dialogs.ShowQrCode();

    void EnterAddress_Click(object sender, RoutedEventArgs e) => window.Dialogs.ShowConnectByAddress();
}
