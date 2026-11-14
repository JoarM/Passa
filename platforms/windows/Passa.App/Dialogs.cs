using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Passa.Windows;
using QRCoder;
using System.Runtime.InteropServices.WindowsRuntime;
using global::Windows.Storage.Streams;

namespace Passa.App;

/// <summary>
/// The app's dialogs: offers, verification codes and pairing. WinUI shows
/// one ContentDialog at a time, so they wait in a queue.
/// </summary>
public sealed class Dialogs
{
    readonly MainWindow window;
    readonly MainViewModel model;
    readonly Queue<Func<Task>> queue = new();
    readonly HashSet<string> resolvedOffers = [];
    readonly Dictionary<string, OfferPrompt> offersWaitingForTrust = [];
    readonly Dictionary<string, OfferPrompt> waitingOffers = [];
    bool showing;
    ContentDialog? open;
    string? openOffer;
    string? openVerification;
    bool closedByCode;

    public Dialogs(MainWindow window, MainViewModel model)
    {
        this.window = window;
        this.model = model;
        model.OfferArrived += (_, offer) =>
        {
            if (window.IsShown)
            {
                Enqueue(() => ShowOffer(offer));
            }
            else
            {
                // A notification asks instead; the prompt waits for the window.
                waitingOffers[offer.TransferId] = offer;
            }
        };
        model.OfferClosed += (_, transfer) =>
        {
            resolvedOffers.Add(transfer);
            waitingOffers.Remove(transfer);
            if (openOffer == transfer)
            {
                CloseOpen();
            }
        };
        // A transfer that ended (e.g. the sender gave up) can't be answered any more.
        model.TransferEnded += (_, item) =>
        {
            resolvedOffers.Add(item.Id);
            waitingOffers.Remove(item.Id);
            if (openOffer == item.Id)
            {
                CloseOpen();
            }
        };
        model.VerificationStarted += (_, prompt) =>
        {
            // Another device asking while the window is hidden gets a notification.
            if (window.IsShown || !prompt.RequestedByPeer)
            {
                Enqueue(() => ShowVerification(prompt));
            }
        };
        model.VerificationEnded += (_, ended) =>
        {
            if (openVerification == ended.DeviceId)
            {
                CloseOpen();
            }
            // After comparing codes, the offer that started it is still waiting.
            if (offersWaitingForTrust.Remove(ended.DeviceId, out var offer) && !resolvedOffers.Contains(offer.TransferId))
            {
                Enqueue(() => ShowOffer(offer));
            }
        };
    }

    /// <summary>The window was opened: ask about offers that arrived while it was hidden, <paramref name="first"/> first.</summary>
    public void ShowWaitingOffers(string? first)
    {
        var offers = waitingOffers.Values
            .OrderBy(o => o.TransferId == first ? 0 : 1)
            .ToList();
        waitingOffers.Clear();
        foreach (var offer in offers)
        {
            Enqueue(() => ShowOffer(offer));
        }
    }

    void Enqueue(Func<Task> show)
    {
        queue.Enqueue(show);
        if (!showing)
        {
            _ = Pump();
        }
    }

    async Task Pump()
    {
        showing = true;
        while (queue.TryDequeue(out var show))
        {
            await show();
        }
        showing = false;
    }

    void CloseOpen()
    {
        closedByCode = true;
        open?.Hide();
    }

    ContentDialog Dialog(string title, UIElement content) => new()
    {
        XamlRoot = window.Content.XamlRoot,
        Style = (Style)Application.Current.Resources["DefaultContentDialogStyle"],
        RequestedTheme = ((FrameworkElement)window.Content).ActualTheme,
        Title = title,
        Content = content,
    };

    async Task<ContentDialogResult> Show(ContentDialog dialog)
    {
        closedByCode = false;
        open = dialog;
        try
        {
            return await dialog.ShowAsync();
        }
        finally
        {
            open = null;
        }
    }

    // The incoming offer prompt (design canvas: "Windows: incoming offer and tray").
    async Task ShowOffer(OfferPrompt offer)
    {
        if (resolvedOffers.Contains(offer.TransferId))
        {
            return;
        }
        var content = new StackPanel { Spacing = 8, MaxWidth = 420 };
        content.Children.Add(Text(offer.Detail, secondary: true));
        if (offer.NamesText.Length > 0)
        {
            content.Children.Add(Text(offer.NamesText));
        }
        var dialog = Dialog(offer.Title, content);
        dialog.PrimaryButtonText = "Accept";
        // Not for a device that's already trusted (e.g. just verified from this offer).
        if (!model.TrustedDevices.Any(d => d.Id == offer.SenderId && !d.IsBlocked))
        {
            dialog.SecondaryButtonText = "Trust…";
        }
        dialog.CloseButtonText = "Decline";
        dialog.DefaultButton = ContentDialogButton.Primary;

        openOffer = offer.TransferId;
        var result = await Show(dialog);
        openOffer = null;
        if (closedByCode)
        {
            return;
        }
        switch (result)
        {
            case ContentDialogResult.Primary:
                model.RespondToOffer(offer.TransferId, accept: true);
                break;
            case ContentDialogResult.Secondary:
                // Compare codes first; the offer comes back afterwards.
                offersWaitingForTrust[offer.SenderId] = offer;
                model.Trust(offer.SenderId);
                break;
            default:
                model.RespondToOffer(offer.TransferId, accept: false);
                break;
        }
    }

    // Comparing verification codes (design canvas: "iOS: trust, asking device").
    async Task ShowVerification(VerificationPrompt prompt)
    {
        var content = new StackPanel { Spacing = 14, MaxWidth = 420 };
        content.Children.Add(Text(prompt.RequestedByPeer
            ? $"{prompt.DeviceName} wants to trust this PC. Check that it shows the same code, and answer there."
            : "Check that both screens show the same code."));
        var code = new Border
        {
            Background = (Brush)Application.Current.Resources["VerificationBackgroundBrush"],
            CornerRadius = new CornerRadius(12),
            Padding = new Thickness(0, 20, 0, 20),
            Child = new TextBlock
            {
                Text = prompt.GroupedCode,
                FontSize = 48,
                FontWeight = FontWeights.SemiBold,
                CharacterSpacing = 200,
                HorizontalAlignment = HorizontalAlignment.Center,
                IsTextSelectionEnabled = false,
            },
        };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(code, string.Join(" ", prompt.Code.ToCharArray()));
        content.Children.Add(code);
        if (!prompt.RequestedByPeer)
        {
            content.Children.Add(Text($"Does {prompt.DeviceName} show the same code?", strong: true));
            content.Children.Add(Text("Trusted devices can send to you without asking. You can remove trust at any time in Settings.", secondary: true));
        }

        var dialog = Dialog(prompt.RequestedByPeer ? $"{prompt.DeviceName} wants to trust this PC" : $"Trust {prompt.DeviceName}?", content);
        if (prompt.RequestedByPeer)
        {
            dialog.CloseButtonText = "Close";
        }
        else
        {
            dialog.PrimaryButtonText = "Yes, it matches";
            dialog.CloseButtonText = "No";
            dialog.DefaultButton = ContentDialogButton.Primary;
        }

        openVerification = prompt.DeviceId;
        var result = await Show(dialog);
        openVerification = null;
        if (!prompt.RequestedByPeer && !closedByCode)
        {
            model.ConfirmVerification(prompt.DeviceId, result == ContentDialogResult.Primary);
        }
    }

    /// <summary>"Show QR code" (design canvas: "Windows: show QR code, connect by address").</summary>
    public void ShowQrCode() => Enqueue(async () =>
    {
        model.RefreshThisDevice();
        await Task.Delay(50);
        var content = new StackPanel { Spacing = 14, MaxWidth = 400 };
        content.Children.Add(Text($"Scan this with Passa on your phone or tablet. The device that scans it trusts {model.ThisDeviceName} straight away, because you're standing right here."));
        if (model.PairingUri is { } uri)
        {
            content.Children.Add(new Border
            {
                Background = new SolidColorBrush(Microsoft.UI.Colors.White),
                CornerRadius = new CornerRadius(12),
                Padding = new Thickness(16),
                HorizontalAlignment = HorizontalAlignment.Center,
                Child = new Image { Source = await QrImage(uri), Width = 220, Height = 220 },
            });
        }
        else
        {
            content.Children.Add(Text("The QR code appears once Passa is connected to a network.", secondary: true));
        }
        var dialog = Dialog("Pair with a QR code", content);
        dialog.CloseButtonText = "Close";
        await Show(dialog);
    });

    /// <summary>
    /// The compact device picker for files chosen outside Passa ("Send with
    /// Passa" in Explorer): one click on a device sends.
    /// </summary>
    public void ShowSendPicker(IReadOnlyList<string> paths) => Enqueue(async () =>
    {
        var what = paths.Count == 1 ? Path.GetFileName(paths[0].TrimEnd('\\')) : $"{paths.Count} items";
        var content = new StackPanel { Spacing = 4, MinWidth = 360 };
        var dialog = Dialog($"Send {what}", content);
        dialog.CloseButtonText = "Cancel";

        if (model.Devices.Count == 0)
        {
            content.Children.Add(Text("No devices found yet. Open Passa on the other device too, on the same network.", secondary: true));
        }
        foreach (var device in model.Devices.ToList())
        {
            var row = new Grid { ColumnSpacing = 12 };
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(36) });
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            row.Children.Add(new Microsoft.UI.Xaml.Shapes.Ellipse
            {
                Width = 36,
                Height = 36,
                Fill = (Brush)Application.Current.Resources["DeviceTintBrush"],
            });
            row.Children.Add(new FontIcon
            {
                Glyph = Ui.DeviceGlyph(device.Type),
                FontSize = 18,
                Foreground = (Brush)Application.Current.Resources["DeviceIconBrush"],
            });
            var labels = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
            labels.Children.Add(Text(device.Name, strong: true));
            labels.Children.Add(Text(device.Subtitle, secondary: true));
            Grid.SetColumn(labels, 1);
            row.Children.Add(labels);

            var button = new Button
            {
                Content = row,
                HorizontalAlignment = HorizontalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Left,
                Padding = new Thickness(10),
                CornerRadius = new CornerRadius(10),
                Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent),
                BorderThickness = new Thickness(0),
            };
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(button, $"Send to {device.Name}");
            button.Click += (_, _) =>
            {
                model.Send(device, paths);
                dialog.Hide();
            };
            content.Children.Add(button);
        }
        await Show(dialog);
    });

    /// <summary>"Enter address".</summary>
    public void ShowConnectByAddress() => Enqueue(async () =>
    {
        var box = new TextBox
        {
            Header = "Address",
            PlaceholderText = "192.168.1.37",
            Description = "An IP address like 192.168.1.37, or a name like annas-iphone.local",
        };
        var content = new StackPanel { Spacing = 14, MaxWidth = 400 };
        content.Children.Add(Text("For when a device doesn't show up by itself. Its address is in Passa's settings on that device."));
        content.Children.Add(box);
        content.Children.Add(Text("Connecting doesn't trust the device. Passa asks before any files arrive, as usual.", secondary: true));
        var dialog = Dialog("Connect by address", content);
        dialog.PrimaryButtonText = "Connect";
        dialog.CloseButtonText = "Cancel";
        dialog.DefaultButton = ContentDialogButton.Primary;
        if (await Show(dialog) == ContentDialogResult.Primary && box.Text.Trim().Length > 0)
        {
            model.ConnectAddress(box.Text.Trim());
        }
    });

    /// <summary>"How to fix it" after a device couldn't be reached.</summary>
    public void ShowFirewallHelp(string deviceName) => Enqueue(async () =>
    {
        var content = new StackPanel { Spacing = 12, MaxWidth = 460 };
        content.Children.Add(Text($"Couldn't reach {deviceName}. Something on this PC or network is probably blocking Passa."));
        var publicNetwork = model.PublicNetworkName;
        content.Children.Add(Text(publicNetwork != null ? $"\"{publicNetwork}\" is set to Public" : "Is this network set to Public?", strong: true));
        content.Children.Add(Text("On Public networks, Windows blocks other devices from reaching this PC. If it's your own network, set it to Private: Settings › Network & internet › your network › Private network."));
        content.Children.Add(Text("Check Windows Firewall", strong: true));
        content.Children.Add(Text("Passa should be allowed for Private networks."));
        content.Children.Add(Text("Guest or office Wi-Fi?", strong: true));
        content.Children.Add(Text("These networks often keep devices apart on purpose. Try your main network, or ask whoever runs it."));
        var dialog = Dialog("Let Passa through", content);
        dialog.PrimaryButtonText = "Open network settings";
        dialog.CloseButtonText = "Close";
        dialog.DefaultButton = publicNetwork != null ? ContentDialogButton.Primary : ContentDialogButton.Close;
        if (await Show(dialog) == ContentDialogResult.Primary)
        {
            await OpenNetworkSettings();
        }
    });

    public static async Task OpenNetworkSettings() =>
        await global::Windows.System.Launcher.LaunchUriAsync(new Uri("ms-settings:network-status"));

    static async Task<BitmapImage> QrImage(string text)
    {
        using var generator = new QRCodeGenerator();
        using var data = generator.CreateQrCode(text, QRCodeGenerator.ECCLevel.Q);
        var png = new PngByteQRCode(data).GetGraphic(10);
        using var stream = new InMemoryRandomAccessStream();
        await stream.WriteAsync(png.AsBuffer());
        stream.Seek(0);
        var image = new BitmapImage();
        await image.SetSourceAsync(stream);
        return image;
    }

    static TextBlock Text(string text, bool secondary = false, bool strong = false)
    {
        var block = new TextBlock
        {
            Text = text,
            TextWrapping = TextWrapping.Wrap,
            Style = (Style)Application.Current.Resources[strong ? "BodyStrongTextBlockStyle" : "BodyTextBlockStyle"],
        };
        if (secondary)
        {
            block.Foreground = (Brush)Application.Current.Resources["TextFillColorSecondaryBrush"];
        }
        return block;
    }
}
