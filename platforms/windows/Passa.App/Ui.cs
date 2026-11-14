using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;
using Passa.Core;
using Passa.Windows;

namespace Passa.App;

/// <summary>Small functions the XAML binds to with x:Bind.</summary>
public static class Ui
{
    /// <summary>Segoe Fluent Icons glyph for a device type (branddesign.md §10).</summary>
    public static string DeviceGlyph(DeviceType type) => type switch
    {
        DeviceType.Desktop => "",
        DeviceType.Laptop => "",
        DeviceType.Phone => "",
        DeviceType.Tablet => "",
        _ => "",
    };

    /// <summary>Each state has its own icon shape, so color is never the only signal.</summary>
    public static string SeverityGlyph(Severity severity) => severity switch
    {
        Severity.Done => "",
        Severity.Neutral => "",
        Severity.NeedsALook => "",
        Severity.Failed => "",
        _ => "",
    };

    public static Brush SeverityBrush(Severity severity) => Brush(severity switch
    {
        Severity.Done => "SeverityDoneBrush",
        Severity.NeedsALook => "SeverityLookBrush",
        Severity.Failed => "SeverityFailedBrush",
        Severity.InProgress => "EmberBrush",
        _ => "SeverityNeutralBrush",
    });

    public static string FollowUpText(FollowUp followUp) => followUp switch
    {
        FollowUp.OpenFolder => "Open folder",
        FollowUp.TryAgain => "Try again",
        FollowUp.FirewallHelp => "How to fix it",
        _ => "",
    };

    public static Visibility Show(bool value) => value ? Visibility.Visible : Visibility.Collapsed;

    public static Visibility Hide(bool value) => value ? Visibility.Collapsed : Visibility.Visible;

    public static Visibility ShowText(string? text) => string.IsNullOrEmpty(text) ? Visibility.Collapsed : Visibility.Visible;

    public static Visibility ShowFollowUp(FollowUp followUp) => followUp == FollowUp.None ? Visibility.Collapsed : Visibility.Visible;

    public static Visibility ShowTrusted(TrustState trust) => trust == TrustState.Trusted ? Visibility.Visible : Visibility.Collapsed;

    public static bool HasText(string? text) => !string.IsNullOrEmpty(text);

    public static string PublicNetworkTitle(string? name) => name is null ? "" : $"\"{name}\" is set to Public";

    public static string ReceivingTitle(bool receiving) => receiving ? "Receiving is on." : "Receiving is off.";

    public static string ReceivingDetail(bool receiving, string name) =>
        receiving ? $"Others nearby see you as {name}." : "Other devices can't see this PC or send to it.";

    public static string FolderText(string? folder) => folder is null ? "" : $"Received files go to {ShortFolder(folder)}";

    /// <summary>"Downloads\Passa" rather than the whole path.</summary>
    public static string ShortFolder(string folder)
    {
        var parts = folder.TrimEnd('\\').Split('\\');
        return parts.Length >= 2 ? $"{parts[^2]}\\{parts[^1]}" : folder;
    }

    static Brush Brush(string key) => (Brush)Application.Current.Resources[key];
}
