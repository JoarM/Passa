using Microsoft.Windows.AppNotifications;
using Microsoft.Windows.AppNotifications.Builder;
using Passa.Core;
using Passa.Windows;

namespace Passa.App;

/// <summary>
/// Windows notifications while the window is hidden (design canvas:
/// "Windows: incoming offer and tray"): offers with Accept and Decline, and
/// finished transfers. Windows draws them; Passa supplies the words.
/// </summary>
public sealed class Notifier : IDisposable
{
    readonly MainViewModel model;
    readonly Func<bool> windowVisible;
    readonly Action<string?> open;
    readonly bool registered;

    /// <param name="open">Shows the window; given a transfer ID, also that offer's prompt.</param>
    public Notifier(MainViewModel model, Func<bool> windowVisible, Action<string?> open)
    {
        this.model = model;
        this.windowVisible = windowVisible;
        this.open = open;
        try
        {
            var manager = AppNotificationManager.Default;
            manager.NotificationInvoked += (_, args) => App.Instance?.Post(() => Invoked(args.Arguments));
            if (IsPackaged())
            {
                // The package manifest names the app, its icon and the activator.
                manager.Register();
            }
            else
            {
                manager.Register("Passa", new Uri(Path.Combine(AppContext.BaseDirectory, "Assets", "Passa.ico")));
            }
            registered = true;
            // Offers from an earlier run (e.g. after a crash) can't be answered any more.
            _ = manager.RemoveAllAsync();
        }
        catch (Exception)
        {
            // Notifications are a convenience; the app works without them.
        }
        model.OfferArrived += (_, offer) => ShowOffer(offer);
        model.OfferClosed += (_, transfer) => Remove(transfer);
        model.TransferEnded += (_, item) =>
        {
            // An offer still on screen (e.g. the sender gave up) is stale now.
            Remove(item.Id);
            ShowFinished(item);
        };
        model.VerificationStarted += (_, prompt) => ShowVerification(prompt);
    }

    /// <summary>Another device wants to trust this PC while the window is hidden: show the code.</summary>
    void ShowVerification(VerificationPrompt prompt)
    {
        if (!registered || windowVisible() || !prompt.RequestedByPeer)
        {
            return;
        }
        Show(new AppNotificationBuilder()
            .AddArgument("action", "open")
            .AddText($"{prompt.DeviceName} wants to trust this PC")
            .AddText($"Verification code {prompt.GroupedCode}. Check that {prompt.DeviceName} shows the same code, and answer there.")
            .SetTag($"v-{prompt.DeviceId[..16]}")
            .BuildNotification());
    }

    void ShowOffer(OfferPrompt offer)
    {
        if (!registered || windowVisible())
        {
            return;
        }
        var notification = new AppNotificationBuilder()
            .AddArgument("action", "open")
            .AddArgument("transfer", offer.TransferId)
            .AddText(offer.Title)
            .AddText($"{offer.Detail}{(offer.NamesText.Length > 0 ? " · " + offer.NamesText : "")}")
            .AddButton(new AppNotificationButton("Accept").AddArgument("action", "accept").AddArgument("transfer", offer.TransferId))
            .AddButton(new AppNotificationButton("Decline").AddArgument("action", "decline").AddArgument("transfer", offer.TransferId))
            .AddButton(new AppNotificationButton("Trust…").AddArgument("action", "open").AddArgument("transfer", offer.TransferId))
            .SetTag(Tag(offer.TransferId))
            .SetScenario(AppNotificationScenario.Reminder)
            .BuildNotification();
        Show(notification);
    }

    void ShowFinished(TransferItem item)
    {
        if (!registered || windowVisible() || item.Severity == Severity.InProgress)
        {
            return;
        }
        // Received files, and anything that didn't go to plan; a plain
        // successful send needs no notification.
        if (item.Direction == Direction.Sending && item.Severity == Severity.Done)
        {
            return;
        }
        var notification = new AppNotificationBuilder()
            .AddArgument("action", "open")
            .AddText(item.Title)
            .AddText(item.Detail)
            .SetTag(Tag(item.Id))
            .BuildNotification();
        Show(notification);
    }

    /// <summary>A one-off tip, e.g. that Passa keeps running in the tray.</summary>
    public void ShowTip(string title, string text)
    {
        if (registered)
        {
            Show(new AppNotificationBuilder().AddArgument("action", "open").AddText(title).AddText(text).BuildNotification());
        }
    }

    static void Show(AppNotification notification)
    {
        try
        {
            AppNotificationManager.Default.Show(notification);
        }
        catch (Exception)
        {
            // Notifications turned off for Passa: nothing to do.
        }
    }

    static void Remove(string transfer)
    {
        try
        {
            _ = AppNotificationManager.Default.RemoveByTagAsync(Tag(transfer));
        }
        catch (Exception)
        {
        }
    }

    /// <summary>Whether Passa runs from its MSIX package (it has a package identity).</summary>
    public static bool IsPackaged()
    {
        try
        {
            return global::Windows.ApplicationModel.Package.Current != null;
        }
        catch (InvalidOperationException)
        {
            return false;
        }
    }

    /// <summary>Tags are limited to 64 characters; transfer IDs are 32.</summary>
    static string Tag(string transfer) => $"t-{transfer}";

    void Invoked(IDictionary<string, string> arguments)
    {
        arguments.TryGetValue("transfer", out var transfer);
        arguments.TryGetValue("action", out var action);
        switch (action)
        {
            case "accept" when transfer != null:
                model.RespondToOffer(transfer, accept: true);
                break;
            case "decline" when transfer != null:
                model.RespondToOffer(transfer, accept: false);
                break;
            default:
                open(transfer);
                break;
        }
    }

    public void Dispose()
    {
        if (registered)
        {
            try
            {
                AppNotificationManager.Default.Unregister();
            }
            catch (Exception)
            {
            }
        }
    }
}
