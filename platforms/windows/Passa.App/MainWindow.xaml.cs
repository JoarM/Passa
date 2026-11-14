using System.Runtime.InteropServices;
using Microsoft.UI.Composition.SystemBackdrops;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Animation;
using Passa.Windows;

namespace Passa.App;

public sealed partial class MainWindow : Window
{
    bool closingForGood;

    public MainWindow(MainViewModel model, bool firstRun) : this()
    {
        Model = model;
        Dialogs = new Dialogs(this, model);
        // Closing hides the window to the tray; Quit in the tray menu exits.
        AppWindow.Closing += (_, e) =>
        {
            if (!closingForGood)
            {
                e.Cancel = true;
                HideRequested?.Invoke();
            }
        };
        if (firstRun)
        {
            Pages.Navigate(typeof(FirstRunPage), this);
        }
        else
        {
            Pages.Navigate(typeof(SendPage), this);
        }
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
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "Passa.ico"));
        AppWindow.Resize(new global::Windows.Graphics.SizeInt32(1280, 800));
    }

    public MainViewModel Model { get; } = null!;
    public Dialogs Dialogs { get; } = null!;

    /// <summary>The user closed the window (it should hide to the tray).</summary>
    public event Action? HideRequested;

    public nint Handle => WinRT.Interop.WindowNative.GetWindowHandle(this);

    /// <summary>Visible and not minimized: the user would see a dialog.</summary>
    public bool IsShown =>
        AppWindow.IsVisible && AppWindow.Presenter is not OverlappedPresenter { State: OverlappedPresenterState.Minimized };

    public void ShowAndActivate()
    {
        if (AppWindow.Presenter is OverlappedPresenter { State: OverlappedPresenterState.Minimized } presenter)
        {
            presenter.Restore();
        }
        AppWindow.Show();
        Activate();
        SetForegroundWindow(Handle);
    }

    public void HideWindow() => AppWindow.Hide();

    public void CloseForGood()
    {
        closingForGood = true;
        Close();
    }

    public void ShowSettings() => Pages.Navigate(typeof(SettingsPage), this, new DrillInNavigationTransitionInfo());

    public void ShowSend()
    {
        if (Pages.CanGoBack)
        {
            Pages.GoBack();
        }
        else
        {
            Pages.Navigate(typeof(SendPage), this, new DrillInNavigationTransitionInfo());
        }
    }

    /// <summary>After the welcome screen: the Send page, with nothing to go back to.</summary>
    public void FinishFirstRun()
    {
        Pages.Navigate(typeof(SendPage), this, new DrillInNavigationTransitionInfo());
        Pages.BackStack.Clear();
        (Application.Current as App)?.FirstRunDone();
    }

    /// <summary>A window that only explains why Passa couldn't start.</summary>
    public static MainWindow Failed(string message)
    {
        var window = new MainWindow { closingForGood = true };
        window.Pages.Content = new TextBlock
        {
            Text = message,
            TextWrapping = TextWrapping.Wrap,
            Margin = new Thickness(32),
            Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"],
        };
        return window;
    }

    [DllImport("user32.dll")]
    static extern bool SetForegroundWindow(nint hwnd);
}
