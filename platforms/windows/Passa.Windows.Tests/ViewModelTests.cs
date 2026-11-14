using System.Collections.Concurrent;
using Passa.Core;
using Passa.Windows;

namespace Passa.Windows.Tests;

/// <summary>A UI thread for tests: the test pumps queued actions in order.</summary>
sealed class PumpedUiThread : IUiThread
{
    readonly BlockingCollection<Action> queue = new();

    public void Post(Action action) => queue.Add(action);

    /// <summary>Runs whatever is queued now.</summary>
    public void PumpPending()
    {
        while (queue.TryTake(out var action))
        {
            action();
        }
    }

    /// <summary>Runs queued actions until <paramref name="done"/> holds.</summary>
    public void PumpUntil(Func<bool> done, string what)
    {
        var deadline = DateTime.UtcNow + TimeSpan.FromSeconds(30);
        while (!done())
        {
            var left = deadline - DateTime.UtcNow;
            if (left <= TimeSpan.Zero || !queue.TryTake(out var action, left))
            {
                throw new TimeoutException($"Timed out waiting for: {what}");
            }
            action();
        }
    }
}

/// <summary>Two view models on loopback, doing what the app's screens do.</summary>
public sealed class ViewModelTests : IDisposable
{
    readonly string dir = Path.Combine(Path.GetTempPath(), "passa-vm-" + Guid.NewGuid().ToString("N"));

    public void Dispose()
    {
        try { Directory.Delete(dir, recursive: true); } catch (IOException) { } catch (UnauthorizedAccessException) { }
    }

    CoreConfig Config(string name) => new(
        DataDir: Path.Combine(dir, name),
        DefaultDeviceName: name,
        DeviceType: DeviceType.Desktop,
        Os: "windows",
        AppVersion: "0.0.0-test",
        Discovery: DiscoveryMode.External,
        BindAddress: "127.0.0.1",
        Port: 0,
        DefaultReceiveFolder: Path.Combine(dir, name + "-inbox"));

    [Fact]
    public void SendAcceptAndFinish()
    {
        var ui = new PumpedUiThread();
        using var receiver = new MainViewModel(ui, Config("Studio PC"), new DpapiSecretStore(Path.Combine(dir, "r-secrets")));
        using var sender = new MainViewModel(ui, Config("Office MacBook"), new DpapiSecretStore(Path.Combine(dir, "s-secrets")));
        receiver.Start();
        sender.Start();
        Assert.Equal("Studio PC", receiver.ThisDeviceName);
        Assert.EndsWith("Studio PC-inbox", receiver.ReceiveFolder);

        OfferPrompt? offer = null;
        receiver.OfferArrived += (_, prompt) => offer = prompt;

        // Connect by address, as on the pairing screen.
        sender.ConnectAddress($"127.0.0.1:{WaitForPort(ui, receiver)}");
        ui.PumpUntil(() => sender.HasDevices, "device found");
        var device = sender.Devices[0];

        var file = Path.Combine(dir, "Notes.pdf");
        Directory.CreateDirectory(dir);
        File.WriteAllBytes(file, new byte[50_000]);
        Assert.True(sender.Send(device, [file]), sender.LastError);
        var outgoing = sender.Transfers[0];
        Assert.Equal($"Sending to {device.Name}", outgoing.Title);

        ui.PumpUntil(() => offer != null, "offer prompt");
        Assert.Equal("Office MacBook wants to send you 1 file", offer!.Title);
        Assert.Equal("Notes.pdf", offer.NamesText);
        receiver.RespondToOffer(offer.TransferId, accept: true);

        var incoming = receiver.Transfers[0];
        ui.PumpUntil(() => !incoming.IsActive && !outgoing.IsActive, "both finished");
        Assert.Equal("Received 1 file from Office MacBook", incoming.Title);
        Assert.Equal(Severity.Done, incoming.Severity);
        Assert.Equal($"Sent 1 file to {device.Name}", outgoing.Title);
        Assert.True(File.Exists(Path.Combine(dir, "Studio PC-inbox", "Notes.pdf")));
    }

    [Fact]
    public void DeclineShowsOnTheSender()
    {
        var ui = new PumpedUiThread();
        using var receiver = new MainViewModel(ui, Config("Studio PC"), new DpapiSecretStore(Path.Combine(dir, "r-secrets")));
        using var sender = new MainViewModel(ui, Config("Office MacBook"), new DpapiSecretStore(Path.Combine(dir, "s-secrets")));
        receiver.Start();
        sender.Start();
        OfferPrompt? offer = null;
        receiver.OfferArrived += (_, prompt) => offer = prompt;

        sender.ConnectAddress($"127.0.0.1:{WaitForPort(ui, receiver)}");
        ui.PumpUntil(() => sender.HasDevices, "device found");
        var file = Path.Combine(dir, "Report.docx");
        Directory.CreateDirectory(dir);
        File.WriteAllBytes(file, new byte[10]);
        sender.Send(sender.Devices[0], [file]);

        ui.PumpUntil(() => offer != null, "offer prompt");
        receiver.RespondToOffer(offer!.TransferId, accept: false);
        var outgoing = sender.Transfers[0];
        ui.PumpUntil(() => !outgoing.IsActive, "sender finished");
        Assert.EndsWith("declined", outgoing.Title);
        Assert.Equal(Severity.Neutral, outgoing.Severity);
        Assert.StartsWith("You declined files from", receiver.Transfers[0].Title);
    }

    /// <summary>The port appears once the core has bound its socket; nothing announces it.</summary>
    static ushort WaitForPort(PumpedUiThread ui, MainViewModel vm)
    {
        for (var i = 0; i < 400; i++)
        {
            vm.RefreshThisDevice();
            ui.PumpPending();
            if (vm.Port is { } port and > 0)
            {
                return port;
            }
            Thread.Sleep(25);
        }
        throw new TimeoutException("the core didn't start listening");
    }
}
