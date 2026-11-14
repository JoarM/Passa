using Microsoft.UI.Composition.SystemBackdrops;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Animation;
using Passa.Windows;

namespace Passa.App;

public sealed partial class MainWindow : Window
{
    public MainWindow(MainViewModel model) : this()
    {
        Model = model;
        Dialogs = new Dialogs(this, model);
        Pages.Navigate(typeof(SendPage), this);
    }

    MainWindow()
    {
        InitializeComponent();
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(TitleBar);
        // Mica on Windows 11; a plain background on Windows 10 (decided 2026-11-14).
        if (MicaController.IsSupported())
        {
            SystemBackdrop = new MicaBackdrop();
        }
        else
        {
            Root.Background = (Brush)Application.Current.Resources["SolidBackgroundFillColorBaseBrush"];
        }
        AppWindow.Resize(new global::Windows.Graphics.SizeInt32(1280, 800));
    }

    public MainViewModel Model { get; } = null!;
    public Dialogs Dialogs { get; } = null!;

    public nint Handle => WinRT.Interop.WindowNative.GetWindowHandle(this);

    public void ShowSettings() => Pages.Navigate(typeof(SettingsPage), this, new DrillInNavigationTransitionInfo());

    public void ShowSend()
    {
        if (Pages.CanGoBack)
        {
            Pages.GoBack();
        }
    }

    /// <summary>A window that only explains why Passa couldn't start.</summary>
    public static MainWindow Failed(string message)
    {
        var window = new MainWindow();
        window.Pages.Content = new TextBlock
        {
            Text = message,
            TextWrapping = TextWrapping.Wrap,
            Margin = new Thickness(32),
            Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"],
        };
        return window;
    }
}
