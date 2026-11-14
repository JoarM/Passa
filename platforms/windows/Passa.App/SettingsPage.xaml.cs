using System.Collections.Specialized;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Navigation;
using Passa.Windows;
using global::Windows.Storage.Pickers;
using global::Windows.System;

namespace Passa.App;

public sealed partial class SettingsPage : Page
{
    MainWindow window = null!;

    public SettingsPage()
    {
        InitializeComponent();
    }

    public MainViewModel Model { get; private set; } = null!;

    public bool HasTrusted => Model?.TrustedDevices.Count > 0;

    public static string OnOff(bool on) => on ? "On" : "Off";

    public static string TrustGlyph(bool blocked) => blocked ? "" : "";

    public static string RemoveText(bool blocked) => blocked ? "Unblock" : "Remove trust";

    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        window = (MainWindow)e.Parameter;
        Model = window.Model;
        NameBox.Text = Model.ThisDeviceName;
        VersionText.Text = $"Passa {typeof(App).Assembly.GetName().Version?.ToString(3)} · Core {Passa.Core.PassaFfi.CoreVersion()}";
        Model.TrustedDevices.CollectionChanged += Trusted_Changed;
        base.OnNavigatedTo(e);
    }

    protected override void OnNavigatedFrom(NavigationEventArgs e)
    {
        Model.TrustedDevices.CollectionChanged -= Trusted_Changed;
        SaveName();
        base.OnNavigatedFrom(e);
    }

    void Trusted_Changed(object? sender, NotifyCollectionChangedEventArgs e) => Bindings.Update();

    void Back_Click(object sender, RoutedEventArgs e) => window.ShowSend();

    void NameBox_LostFocus(object sender, RoutedEventArgs e) => SaveName();

    void NameBox_KeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.Enter)
        {
            SaveName();
        }
    }

    void SaveName()
    {
        var name = NameBox.Text.Trim();
        if (name.Length > 0 && name != Model.ThisDeviceName)
        {
            Model.Rename(name);
            Model.RefreshThisDevice();
        }
    }

    async void ChangeFolder_Click(object sender, RoutedEventArgs e)
    {
        var picker = new FolderPicker();
        picker.FileTypeFilter.Add("*");
        WinRT.Interop.InitializeWithWindow.Initialize(picker, window.Handle);
        if (await picker.PickSingleFolderAsync() is { } folder)
        {
            Model.SetReceiveFolder(folder.Path);
            Model.RefreshThisDevice();
        }
    }

    void Untrust_Click(object sender, RoutedEventArgs e)
    {
        if (((FrameworkElement)sender).Tag is string id)
        {
            Model.Untrust(id);
        }
    }

    async void Block_Click(object sender, RoutedEventArgs e)
    {
        if (((FrameworkElement)sender).Tag is not string id)
        {
            return;
        }
        var name = Model.NameOf(id);
        var dialog = new ContentDialog
        {
            XamlRoot = XamlRoot,
            Style = (Style)Application.Current.Resources["DefaultContentDialogStyle"],
            Title = $"Block {name}?",
            Content = new TextBlock
            {
                Text = $"{name} won't be able to send you files: its offers are declined automatically, and you won't see them. You can unblock it here at any time.",
                TextWrapping = TextWrapping.Wrap,
            },
            PrimaryButtonText = "Block",
            CloseButtonText = "Cancel",
            DefaultButton = ContentDialogButton.Close,
        };
        if (await dialog.ShowAsync() == ContentDialogResult.Primary)
        {
            Model.Block(id);
        }
    }
}
