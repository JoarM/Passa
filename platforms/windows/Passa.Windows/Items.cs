using CommunityToolkit.Mvvm.ComponentModel;
using Passa.Core;

namespace Passa.Windows;

/// <summary>A device tile in the device list.</summary>
public sealed partial class DeviceItem : ObservableObject
{
    public DeviceItem(Device device) => Update(device);

    public string Id { get; private set; } = "";

    [ObservableProperty] private string name = "";
    [ObservableProperty] private string subtitle = "";
    [ObservableProperty] private DeviceType type;
    [ObservableProperty] private TrustState trust;
    [ObservableProperty] private string shortFingerprint = "";

    public bool IsTrusted => Trust == TrustState.Trusted;

    public void Update(Device device)
    {
        Id = device.Id;
        Name = device.Name;
        Type = device.DeviceType;
        Trust = device.Trust;
        ShortFingerprint = device.ShortFingerprint;
        Subtitle = Format.DeviceSubtitle(device.DeviceType, device.Trust, device.ShortFingerprint);
        OnPropertyChanged(nameof(IsTrusted));
    }
}

/// <summary>A trusted or blocked device in settings.</summary>
public sealed record TrustedItem(string Id, string Name, TrustState Trust, string Detail)
{
    public bool IsBlocked => Trust == TrustState.Blocked;

    public static TrustedItem From(TrustedDevice device)
    {
        // English only for now (branddesign.md §11), so not the system's month names.
        var since = DateTimeOffset.FromUnixTimeMilliseconds(device.SinceUnixMs).ToLocalTime()
            .ToString("d MMM yyyy", System.Globalization.CultureInfo.InvariantCulture);
        var detail = device.Trust == TrustState.Blocked
            ? $"{device.ShortFingerprint} · blocked since {since} · its offers are declined without asking you"
            : $"{device.ShortFingerprint} · trusted since {since}{LastSeen(device.LastSeenUnixMs)}";
        return new(device.Id, device.Name, device.Trust, detail);
    }

    static string LastSeen(long? unixMs)
    {
        if (unixMs is not { } ms)
        {
            return "";
        }
        var days = (DateTime.Now.Date - DateTimeOffset.FromUnixTimeMilliseconds(ms).ToLocalTime().Date).Days;
        return days switch
        {
            0 => " · seen today",
            1 => " · seen yesterday",
            _ => $" · seen {days} days ago",
        };
    }
}

/// <summary>A card in the transfer list, live while the transfer runs.</summary>
public sealed partial class TransferItem : ObservableObject
{
    public TransferItem(string id, Direction direction, string deviceName, string what)
    {
        Id = id;
        Direction = direction;
        DeviceName = deviceName;
        Apply(Wording.InProgress(direction, deviceName, what));
    }

    public string Id { get; }
    public Direction Direction { get; }
    public string DeviceName { get; }
    public DateTimeOffset StartedAt { get; } = DateTimeOffset.Now;
    public ulong FileCount { get; set; }
    public ulong TotalSize { get; set; }
    public List<(string Path, FileFailure Failure)> FailedFiles { get; } = [];

    /// <summary>What was sent, so "Try again" can resend it.</summary>
    public IReadOnlyList<string> SentPaths { get; init; } = [];
    public string? DeviceId { get; init; }

    [ObservableProperty] private string title = "";
    [ObservableProperty] private string detail = "";
    [ObservableProperty] private Severity severity;
    [ObservableProperty] private FollowUp followUp;
    [ObservableProperty] private double percent;
    [ObservableProperty] private bool hasProgress;
    [ObservableProperty] private string progressText = "";
    [ObservableProperty] private string speedText = "";

    public bool IsActive => Severity == Severity.InProgress;

    private string timeLeft = "";
    private long timeLeftSince;

    public void Progress(ulong done, ulong total, ulong bytesPerSecond, long? nowMs = null)
    {
        var now = nowMs ?? Environment.TickCount64;
        HasProgress = total > 0;
        Percent = total == 0 ? 0 : 100.0 * done / total;
        ProgressText = $"{Format.Size(done)} of {Format.Size(total)}";
        // The estimate moves with every report: change it only every few seconds.
        var estimate = Format.TimeLeft(done, total, bytesPerSecond);
        if (estimate.Length == 0 || timeLeft.Length == 0 || now - timeLeftSince >= Format.TimeLeftHoldMs)
        {
            timeLeft = estimate;
            timeLeftSince = now;
        }
        var left = timeLeft;
        SpeedText = left.Length == 0 ? Format.Speed(bytesPerSecond) : $"{Format.Speed(bytesPerSecond)} · {left}";
    }

    public void Apply(TransferText text)
    {
        Title = text.Title;
        Detail = text.Detail;
        Severity = text.Severity;
        FollowUp = text.FollowUp;
        if (text.Severity != Severity.InProgress)
        {
            HasProgress = false;
        }
        OnPropertyChanged(nameof(IsActive));
    }
}

/// <summary>An offer waiting for the user's answer.</summary>
public sealed record OfferPrompt(
    string TransferId,
    string SenderId,
    string SenderName,
    string ShortFingerprint,
    ulong FileCount,
    ulong TotalSize,
    IReadOnlyList<string> Names)
{
    public string Title => $"{SenderName} wants to send you {Format.Files(FileCount)}";
    public string Detail => $"{Format.Size(TotalSize)} · Device code {ShortFingerprint}";
    public string NamesText => Format.Names(Names);
}

/// <summary>A verification code to show (protocol.md §7.3).</summary>
public sealed record VerificationPrompt(string DeviceId, string DeviceName, string Code, bool RequestedByPeer)
{
    /// <summary>"482 913": two groups, easy to compare (branddesign.md §8).</summary>
    public string GroupedCode => Code.Length == 6 ? $"{Code[..3]} {Code[3..]}" : Code;
}
