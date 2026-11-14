using Passa.Core;

namespace Passa.Windows;

/// <summary>How a transfer card looks: its icon and color family.</summary>
public enum Severity
{
    InProgress,
    Done,
    Neutral,
    NeedsALook,
    Failed,
}

/// <summary>The one follow-up action a card can offer.</summary>
public enum FollowUp
{
    None,
    OpenFolder,
    TryAgain,
    FirewallHelp,
}

/// <summary>What a transfer card says.</summary>
public sealed record TransferText(string Title, string Detail, Severity Severity, FollowUp FollowUp = FollowUp.None);

/// <summary>What happened to the files of a transfer, for its final card.</summary>
public sealed record TransferFacts(
    Direction Direction,
    string DeviceName,
    ulong FileCount,
    ulong TotalSize,
    TimeSpan Elapsed,
    IReadOnlyList<(string Path, FileFailure Failure)> FailedFiles,
    string? ReceiveFolder);

/// <summary>
/// The words for every way a transfer ends, from the design canvas board
/// "Every way a transfer ends" (branddesign.md §11). The same on every
/// platform: plain, no blame, and a next step when there is one.
/// </summary>
public static class Wording
{
    public static TransferText InProgress(Direction direction, string deviceName, string what) =>
        new(direction == Direction.Sending ? $"Sending to {deviceName}" : $"Receiving from {deviceName}",
            what, Severity.InProgress);

    public static TransferText Finished(TransferFacts facts, TransferOutcome outcome)
    {
        var device = facts.DeviceName;
        var sending = facts.Direction == Direction.Sending;
        switch (outcome)
        {
            case TransferOutcome.Completed c when c.FilesFailed == 0:
                return sending
                    ? new($"Sent {Format.Files(c.FilesSucceeded)} to {device}", SizeAndTime(facts), Severity.Done)
                    : new($"Received {Format.Files(c.FilesSucceeded)} from {device}",
                        facts.ReceiveFolder is { } folder ? $"Saved in {Path.GetFileName(folder.TrimEnd('\\'))}" : SizeAndTime(facts),
                        Severity.Done, FollowUp.OpenFolder);

            case TransferOutcome.Completed c:
                var total = c.FilesSucceeded + c.FilesFailed;
                var title = sending
                    ? $"Sent {c.FilesSucceeded} of {total} files to {device}"
                    : $"Received {c.FilesSucceeded} of {total} files from {device}";
                return new(title, FailedDetail(facts.FailedFiles, (int)c.FilesFailed), Severity.NeedsALook,
                    sending ? FollowUp.TryAgain : FollowUp.OpenFolder);

            case TransferOutcome.Declined d when sending:
                return d.Status switch
                {
                    OfferStatus.InsufficientSpace => new($"{device} doesn't have enough space",
                        $"These files need {Format.Size(facts.TotalSize)}. Free up space on it, or send fewer files.", Severity.NeedsALook),
                    OfferStatus.Busy => new($"{device} is busy", "Try again in a moment.", Severity.Neutral, FollowUp.TryAgain),
                    OfferStatus.InvalidOffer => new($"{device} couldn't accept these files", "Try sending them again.", Severity.Failed, FollowUp.TryAgain),
                    _ when d.Reason == DeclineReason.RateLimited => new($"{device} is busy", "Try again in a moment.", Severity.Neutral, FollowUp.TryAgain),
                    _ when d.Reason == DeclineReason.Timeout => new($"{device} didn't answer", "Nobody accepted the files in time.", Severity.Neutral, FollowUp.TryAgain),
                    _ => new($"{device} declined", Format.Files(facts.FileCount), Severity.Neutral),
                };

            case TransferOutcome.Declined d:
                return d.Reason == DeclineReason.Timeout
                    ? new($"Files from {device} weren't accepted in time", Format.Files(facts.FileCount), Severity.Neutral)
                    : new($"You declined files from {device}", Format.Files(facts.FileCount), Severity.Neutral);

            case TransferOutcome.Cancelled c:
                var cancelled = c.ByPeer
                    ? $"{device} cancelled the transfer"
                    : sending ? $"You cancelled sending to {device}" : $"You cancelled receiving from {device}";
                return new(cancelled, "", Severity.Neutral);

            case TransferOutcome.Failed f:
                return FailedText(f.Error, device);

            default:
                return new($"Transfer with {device} ended", "", Severity.Neutral);
        }
    }

    static TransferText FailedText(TransferError error, string device) => error switch
    {
        TransferError.Unreachable => new($"Couldn't reach {device}", "A firewall might be blocking Passa.", Severity.Failed, FollowUp.FirewallHelp),
        TransferError.IdentityMismatch => new("This isn't the device you expected",
            $"A different device answered as {device}. For your safety, nothing was sent.", Severity.Failed),
        TransferError.ConnectionLost or TransferError.TimedOut => new("The connection was lost",
            "Make sure both devices are still on the same Wi-Fi, then try again.", Severity.Failed, FollowUp.TryAgain),
        TransferError.OfferTooLarge => new("Too many files to send at once", "Send them in a few smaller groups.", Severity.Failed),
        TransferError.NothingToSend => new("None of these files can be sent", "They may have been moved or deleted.", Severity.Failed),
        TransferError.ConnectFailed => new($"Couldn't connect to {device}", "It may have turned off receiving.", Severity.Failed, FollowUp.TryAgain),
        TransferError.Storage => new("Couldn't read the files", "They may have been moved, or be open in another app.", Severity.Failed, FollowUp.TryAgain),
        TransferError.InvalidOffer => new($"{device} couldn't accept these files", "Try sending them again.", Severity.Failed, FollowUp.TryAgain),
        _ => new($"Something went wrong with {device}", "Try again. If it keeps happening, update Passa on both devices.", Severity.Failed, FollowUp.TryAgain),
    };

    static string SizeAndTime(TransferFacts facts)
    {
        var seconds = Math.Max(1, (int)Math.Round(facts.Elapsed.TotalSeconds));
        var time = seconds < 60 ? $"{seconds} s" : $"{(seconds + 30) / 60} min";
        return $"{Format.Size(facts.TotalSize)} in {time}";
    }

    static string FailedDetail(IReadOnlyList<(string Path, FileFailure Failure)> failed, int count)
    {
        if (failed.Count == 0)
        {
            return count == 1 ? "1 file failed." : $"{count} files failed.";
        }
        var (path, failure) = failed[0];
        var name = Path.GetFileName(path.Replace('/', '\\'));
        var why = failure switch
        {
            FileFailure.ReadFailed or FileFailure.SourceChanged => "couldn't be read. It may have changed while sending.",
            FileFailure.WriteFailed => "couldn't be saved.",
            FileFailure.HashMismatch or FileFailure.SizeMismatch => "arrived damaged and was removed.",
            _ => "failed.",
        };
        var more = count > 1 ? $" {count - 1} more failed too." : "";
        return $"{name} {why}{more}";
    }
}
