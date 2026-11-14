using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using Passa.Windows;
using global::Windows.Storage.Pickers;

namespace Passa.App;

/// <summary>
/// The welcome screen. It never asks for a name, except when Windows made
/// the PC's name up (e.g. "DESKTOP-4F7K2Q"), which means nothing to others
/// (branddesign.md §12).
/// </summary>
public sealed partial class FirstRunPage : Page
{
    MainWindow window = null!;
    MainViewModel model = null!;

    public FirstRunPage()
    {
        InitializeComponent();
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        window = (MainWindow)e.Parameter;
        model = window.Model;
        NameText.Text = model.ThisDeviceName;
        FolderText.Text = model.ReceiveFolder is { } folder ? Ui.ShortFolder(folder) : "";
        if (DeviceInfo.LooksGenerated(model.ThisDeviceName))
        {
            NameRow.Visibility = Visibility.Collapsed;
            NameBox.Visibility = Visibility.Visible;
            NameBox.Text = DeviceInfo.SuggestedName(await DeviceInfo.FirstNameAsync(), DeviceInfo.Type());
        }
    }

    void ChangeName_Click(object sender, RoutedEventArgs e)
    {
        NameRow.Visibility = Visibility.Collapsed;
        NameBox.Visibility = Visibility.Visible;
        NameBox.Header = "Device name";
        NameBox.Description = "What others see in their device list";
        NameBox.Text = model.ThisDeviceName;
        NameBox.Focus(FocusState.Programmatic);
    }

    async void ChangeFolder_Click(object sender, RoutedEventArgs e)
    {
        var picker = new FolderPicker();
        picker.FileTypeFilter.Add("*");
        WinRT.Interop.InitializeWithWindow.Initialize(picker, window.Handle);
        if (await picker.PickSingleFolderAsync() is { } folder)
        {
            model.SetReceiveFolder(folder.Path);
            FolderText.Text = Ui.ShortFolder(folder.Path);
            model.RefreshThisDevice();
        }
    }

    void GetStarted_Click(object sender, RoutedEventArgs e)
    {
        if (NameBox.Visibility == Visibility.Visible)
        {
            var name = NameBox.Text.Trim();
            if (name.Length > 0 && name != model.ThisDeviceName)
            {
                model.Rename(name);
                model.RefreshThisDevice();
            }
        }
        window.FinishFirstRun();
    }
}
