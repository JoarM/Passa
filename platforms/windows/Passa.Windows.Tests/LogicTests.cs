using Passa.Core;
using Passa.Windows;

namespace Passa.Windows.Tests;

public class FormatTests
{
    [Theory]
    [InlineData(12ul, "12 B")]
    [InlineData(1_500ul, "1.5 KB")]
    [InlineData(320_000ul, "320 KB")]
    [InlineData(18_000_000ul, "18 MB")]
    [InlineData(2_200_000_000ul, "2.2 GB")]
    public void SizesUseDecimalUnitsLikePassaCli(ulong bytes, string expected) =>
        Assert.Equal(expected, Format.Size(bytes));

    [Fact]
    public void SpeedAndTimeLeft()
    {
        Assert.Equal("112.4 MB/s", Format.Speed(112_400_000));
        Assert.Equal("8 s left", Format.TimeLeft(1_400_000_000, 2_200_000_000, 100_000_000));
        Assert.Equal("About 3 min left", Format.TimeLeft(0, 18_000_000_000, 100_000_000));
        Assert.Equal("", Format.TimeLeft(0, 100, 0));
        // Between 10 s and a minute, in steps of 5 s.
        Assert.Equal("About 25 s left", Format.TimeLeft(0, 2_330_000_000, 100_000_000));
        Assert.Equal("About 1 min left", Format.TimeLeft(0, 5_900_000_000, 100_000_000));
    }

    [Fact]
    public void TimeLeftChangesOnlyEveryFewSeconds()
    {
        var item = new TransferItem("t", Direction.Receiving, "Studio PC", "Big.iso");
        item.Progress(0, 3_000_000_000, 100_000_000, nowMs: 0);
        Assert.Equal("100.0 MB/s · About 30 s left", item.SpeedText);
        // A burst of speed a second later doesn't move it yet…
        item.Progress(100_000_000, 3_000_000_000, 200_000_000, nowMs: 1_000);
        Assert.Equal("200.0 MB/s · About 30 s left", item.SpeedText);
        // …five seconds after it was shown, it does.
        item.Progress(600_000_000, 3_000_000_000, 200_000_000, nowMs: 5_000);
        Assert.Equal("200.0 MB/s · About 10 s left", item.SpeedText);
    }

    [Fact]
    public void NamesListTheFirstThree()
    {
        Assert.Equal("Notes.pdf", Format.Names(["Notes.pdf"]));
        Assert.Equal("Holiday.jpg, Beach.jpg and Notes.pdf", Format.Names(["Holiday.jpg", "Beach.jpg", "Notes.pdf"]));
        Assert.Equal("A, B, C and more", Format.Names(["A", "B", "C", "D"]));
    }

    [Fact]
    public void DeviceSubtitleShowsTrustOrType()
    {
        Assert.Equal("Trusted · K7QX", Format.DeviceSubtitle(DeviceType.Phone, TrustState.Trusted, "K7QX"));
        Assert.Equal("Phone · PZ4D", Format.DeviceSubtitle(DeviceType.Phone, TrustState.Unknown, "PZ4D"));
    }
}

public class WordingTests
{
    static TransferFacts Facts(Direction direction, params (string, FileFailure)[] failed) =>
        new(direction, "Anna's iPhone", 3, 18_000_000, TimeSpan.FromSeconds(2), failed, @"C:\Users\Anna\Downloads\Passa");

    [Fact]
    public void CompletedTransfers()
    {
        var sent = Wording.Finished(Facts(Direction.Sending), new TransferOutcome.Completed(3, 0));
        Assert.Equal("Sent 3 files to Anna's iPhone", sent.Title);
        Assert.Equal("18 MB in 2 s", sent.Detail);
        Assert.Equal(Severity.Done, sent.Severity);

        var received = Wording.Finished(Facts(Direction.Receiving), new TransferOutcome.Completed(3, 0));
        Assert.Equal("Received 3 files from Anna's iPhone", received.Title);
        Assert.Equal("Saved in Passa", received.Detail);
        Assert.Equal(FollowUp.OpenFolder, received.FollowUp);
    }

    [Fact]
    public void PartlyFailedNamesTheFile()
    {
        var text = Wording.Finished(Facts(Direction.Sending, ("Docs/Notes.pdf", new FileFailure.ReadFailed())),
            new TransferOutcome.Completed(2, 1));
        Assert.Equal("Sent 2 of 3 files to Anna's iPhone", text.Title);
        Assert.Equal("Notes.pdf couldn't be read. It may have changed while sending.", text.Detail);
        Assert.Equal(Severity.NeedsALook, text.Severity);
    }

    [Fact]
    public void DeclinesAndCancels()
    {
        Assert.Equal("Anna's iPhone declined",
            Wording.Finished(Facts(Direction.Sending), new TransferOutcome.Declined(OfferStatus.Declined, DeclineReason.User)).Title);
        Assert.Equal("Anna's iPhone doesn't have enough space",
            Wording.Finished(Facts(Direction.Sending), new TransferOutcome.Declined(OfferStatus.InsufficientSpace, DeclineReason.Unspecified)).Title);
        Assert.Equal("You declined files from Anna's iPhone",
            Wording.Finished(Facts(Direction.Receiving), new TransferOutcome.Declined(OfferStatus.Declined, DeclineReason.User)).Title);
        Assert.Equal("Anna's iPhone cancelled the transfer",
            Wording.Finished(Facts(Direction.Receiving), new TransferOutcome.Cancelled(true)).Title);
        Assert.Equal("You cancelled sending to Anna's iPhone",
            Wording.Finished(Facts(Direction.Sending), new TransferOutcome.Cancelled(false)).Title);
    }

    [Fact]
    public void FailuresSayWhatToDo()
    {
        var unreachable = Wording.Finished(Facts(Direction.Sending), new TransferOutcome.Failed(new TransferError.Unreachable()));
        Assert.Equal("Couldn't reach Anna's iPhone", unreachable.Title);
        Assert.Equal(FollowUp.FirewallHelp, unreachable.FollowUp);

        var mismatch = Wording.Finished(Facts(Direction.Sending), new TransferOutcome.Failed(new TransferError.IdentityMismatch()));
        Assert.Equal("This isn't the device you expected", mismatch.Title);
        Assert.Contains("nothing was sent", mismatch.Detail);

        var lost = Wording.Finished(Facts(Direction.Receiving), new TransferOutcome.Failed(new TransferError.ConnectionLost()));
        Assert.Equal("The connection was lost", lost.Title);
    }
}

public class DeviceInfoTests
{
    [Theory]
    [InlineData("DESKTOP-4F7K2Q", true)]
    [InlineData("LAPTOP-8H2J3K9L", true)]
    [InlineData("Studio PC", false)]
    [InlineData("Annas-Desktop", false)]
    [InlineData("DESKTOP", false)]
    public void GeneratedNamesAreRecognized(string name, bool generated) =>
        Assert.Equal(generated, DeviceInfo.LooksGenerated(name));

    [Fact]
    public void SuggestedNames()
    {
        Assert.Equal("Anna's PC", DeviceInfo.SuggestedName("Anna", DeviceType.Desktop));
        Assert.Equal("Anna's laptop", DeviceInfo.SuggestedName("Anna", DeviceType.Laptop));
        Assert.Equal("My PC", DeviceInfo.SuggestedName(null, DeviceType.Desktop));
    }

    [Fact]
    public void DownloadsFolderExists() => Assert.True(Directory.Exists(DeviceInfo.DownloadsFolder()));
}

public class DpapiSecretStoreTests : IDisposable
{
    readonly string dir = Path.Combine(Path.GetTempPath(), "passa-dpapi-" + Guid.NewGuid().ToString("N"));

    public void Dispose()
    {
        try { Directory.Delete(dir, recursive: true); } catch (IOException) { }
    }

    [Fact]
    public void RoundTripAndEncryptedAtRest()
    {
        var store = new DpapiSecretStore(dir);
        byte[] secret = [1, 2, 3, 4, 5, 6, 7, 8];
        Assert.Null(store.Get("device-key"));
        store.Set("device-key", secret);
        Assert.Equal(secret, store.Get("device-key"));
        // The file on disk isn't the plain secret.
        var onDisk = File.ReadAllBytes(Path.Combine(dir, "device-key.bin"));
        Assert.DoesNotContain(Convert.ToHexString(secret), Convert.ToHexString(onDisk));
        store.Delete("device-key");
        Assert.Null(store.Get("device-key"));
    }

    [Fact]
    public void BadNamesAndDamagedFilesAreErrors()
    {
        var store = new DpapiSecretStore(dir);
        Assert.Throws<StorageException.InvalidPath>(() => store.Set("../escape", [1]));
        Directory.CreateDirectory(dir);
        File.WriteAllBytes(Path.Combine(dir, "device-key.bin"), [9, 9, 9]);
        Assert.Throws<StorageException.Io>(() => store.Get("device-key"));
    }
}

public class AppStateTests
{
    [Fact]
    public void RoundTripAndDamagedFileStartsOver()
    {
        var dir = Path.Combine(Path.GetTempPath(), "passa-state-" + Guid.NewGuid().ToString("N"));
        try
        {
            Assert.False(AppState.Load(dir).FirstRunDone);
            new AppState { FirstRunDone = true }.Save(dir);
            Assert.True(AppState.Load(dir).FirstRunDone);
            File.WriteAllText(Path.Combine(dir, "windows-app.json"), "{ not json");
            Assert.False(AppState.Load(dir).FirstRunDone);
        }
        finally
        {
            Directory.Delete(dir, recursive: true);
        }
    }

    [Fact]
    public void PublicNetworkCheckNeverThrows()
    {
        // The answer depends on this machine's network; it must just not fail.
        var name = NetworkCategory.PublicNetworkName();
        Assert.True(name == null || name.Length > 0);
    }

    [Fact]
    public void DeviceTypeIsKnown() => Assert.NotEqual(DeviceType.Unspecified, DeviceInfo.Type());
}
