using Passa.Core;

namespace Passa.Core.Tests;

/// Loads passa_ffi through the generated bindings and transfers files with a
/// passa-cli process as the other device (roadmap.md, Milestone 6).
public class BindingTests
{
    static readonly TransferOutcome OneFile = new TransferOutcome.Completed(FilesSucceeded: 1, FilesFailed: 0);

    [Fact]
    public void LibraryLoads()
    {
        Assert.False(string.IsNullOrEmpty(PassaFfi.CoreVersion()));
        Assert.Contains("firewall", PassaFfi.TransferErrorMessage(new TransferError.Unreachable()));
    }

    [Fact]
    public void IdentityIsKeptInTheSecretStore()
    {
        using var dir = new TempDir();
        var secrets = new MemorySecrets();
        string first;
        using (var core = new PassaCore(Setup.Config(dir.Join("a"), "A", dir.Path), new Listener(), secrets))
        {
            var me = core.ThisDevice();
            first = me.Id;
            Assert.Equal(52, me.Id.Length);
            Assert.StartsWith(me.ShortFingerprint, me.Fingerprint);
            Assert.Equal("A", me.Name);
        }
        Assert.Equal(1, secrets.Count);
        using var again = new PassaCore(Setup.Config(dir.Join("b"), "A", dir.Path), new Listener(), secrets);
        Assert.Equal(first, again.ThisDevice().Id);
    }

    [Fact]
    public void SendsToCliPeer()
    {
        using var dir = new TempDir();
        var inbox = dir.Join("inbox");
        var (cli, port) = Cli.Listen(dir.Join("cli"), inbox);
        using var _ = cli;

        Directory.CreateDirectory(dir.Join("outbox", "Album"));
        File.WriteAllText(dir.Join("outbox", "Album", "a.txt"), "alpha");
        File.WriteAllBytes(dir.Join("outbox", "Album", "b.bin"), Enumerable.Repeat((byte)7, 300_000).ToArray());

        var events = new Listener();
        using var core = new PassaCore(Setup.Config(dir.Join("core"), "CSharp", dir.Join("unused")), events, new MemorySecrets());
        core.Start();
        var device = Setup.Connect(core, events, port);

        var transfer = core.Send(device.Id, [new SendItem.Path(dir.Join("outbox", "Album"))]);
        var outcome = events.WaitFor(e =>
            e is Event.TransferFinished f && f.Transfer == transfer ? f : null);
        Assert.Equal(Direction.Sending, outcome.Direction);
        var completed = Assert.IsType<TransferOutcome.Completed>(outcome.Outcome);
        Assert.Equal(0u, completed.FilesFailed);

        Assert.Equal(0, cli.WaitForExit());
        Assert.Equal("alpha", File.ReadAllText(Path.Combine(inbox, "Album", "a.txt")));
        Assert.Equal(300_000, new FileInfo(Path.Combine(inbox, "Album", "b.bin")).Length);
    }

    [Fact]
    public void ReceivesFromCliPeer()
    {
        using var dir = new TempDir();
        var inbox = dir.Join("inbox");
        var events = new Listener();
        using var core = new PassaCore(Setup.Config(dir.Join("core"), "CSharp", inbox), events, new MemorySecrets());
        core.Start();
        var port = Setup.WaitForPort(core);

        var file = dir.Join("hello.txt");
        File.WriteAllText(file, "hello from the CLI");
        using var cli = Cli.Send(dir.Join("cli"), port, file);

        var offer = events.WaitFor(e => e as Event.IncomingOffer);
        Assert.Equal("Cli", offer.Offer.SenderName);
        Assert.Equal(1ul, offer.Offer.FileCount);
        Assert.Equal(["hello.txt"], offer.Offer.Names);
        core.RespondToOffer(offer.Transfer, accept: true);

        var outcome = events.WaitFor(e =>
            e is Event.TransferFinished f && f.Transfer == offer.Transfer ? f : null);
        Assert.Equal(Direction.Receiving, outcome.Direction);
        Assert.Equal(OneFile, outcome.Outcome);
        Assert.Equal(0, cli.WaitForExit());
        Assert.Equal("hello from the CLI", File.ReadAllText(Path.Combine(inbox, "hello.txt")));
    }

    [Fact]
    public void SendsThroughACSharpStorageProvider()
    {
        using var dir = new TempDir();
        var inbox = dir.Join("inbox");
        var (cli, port) = Cli.Listen(dir.Join("cli"), inbox);
        using var _ = cli;

        var source = dir.Join("picked.bin");
        File.WriteAllBytes(source, Enumerable.Repeat((byte)1, 50_000).ToArray());
        var storage = new AppStorage(new Dictionary<string, string> { ["content://picked"] = source });

        var events = new Listener();
        using var core = PassaCore.WithStorage(Setup.Config(dir.Join("core"), "Phone", null), events, storage, new MemorySecrets());
        core.Start();
        var device = Setup.Connect(core, events, port);

        var transfer = core.Send(device.Id, [new SendItem.Handle("content://picked", "Shared/picked.bin", 50_000, null)]);
        var outcome = events.WaitFor(e =>
            e is Event.TransferFinished f && f.Transfer == transfer ? f : null);
        Assert.Equal(OneFile, outcome.Outcome);
        Assert.Equal(0, cli.WaitForExit());
        Assert.Equal(50_000, new FileInfo(Path.Combine(inbox, "Shared", "picked.bin")).Length);

        // The source is released on a background thread once it's sent.
        SpinWait.SpinUntil(() => storage.Released.Count > 0, TimeSpan.FromSeconds(5));
        Assert.Equal(["content://picked"], storage.Released);
    }

    [Fact]
    public void ErrorsBecomeExceptions()
    {
        using var dir = new TempDir();
        using var core = new PassaCore(Setup.Config(dir.Path, "A", dir.Path), new Listener(), new MemorySecrets());
        Assert.Throws<CoreException.InvalidArgument>(() => core.Send("not-a-device", []));
        Assert.Throws<CoreException.UnknownTransfer>(() => core.RespondToOffer("xyz", true));
        Assert.Throws<CoreException.NotConnected>(() => core.TrustDevice(new string('a', 52)));

        var badAddress = Setup.Config(dir.Join("b"), "A", dir.Path) with { BindAddress = "not-an-ip" };
        Assert.Throws<CoreException.InvalidArgument>(() => new PassaCore(badAddress, new Listener(), new MemorySecrets()));
    }

    [Fact]
    public void ExceptionsFromCSharpCallbacksReachTheCore()
    {
        using var dir = new TempDir();
        // A key store that fails, e.g. DPAPI refusing: the core can't load its identity.
        var error = Assert.Throws<CoreException.Identity>(() =>
            new PassaCore(Setup.Config(dir.Path, "A", dir.Path), new Listener(), new FailingSecrets()));
        Assert.Contains("key store unavailable", error.detail);
    }

    sealed class FailingSecrets : SecretStore
    {
        public byte[]? Get(string key) => throw new StorageException.Io("key store unavailable");
        public void Set(string key, byte[] value) => throw new StorageException.Io("key store unavailable");
        public void Delete(string key) => throw new StorageException.Io("key store unavailable");
    }

    /// Like a mobile app's provider: sources are IDs the app maps to files.
    sealed class AppStorage(Dictionary<string, string> sources) : StorageProvider
    {
        public List<string> Released { get; } = [];

        public PlatformFile OpenSource(string sourceId) =>
            sources.TryGetValue(sourceId, out var path)
                ? new PlatformFile.Path(path)
                : throw new StorageException.NotFound();

        public void ReleaseSource(string sourceId)
        {
            lock (Released) { Released.Add(sourceId); }
        }

        public void CreateDirectory(string transfer, string relativePath) => throw new StorageException.Unsupported();
        public OutputFile CreateOutput(string transfer, string relativePath, ulong size) => throw new StorageException.Unsupported();
        public string CommitOutput(string outputId, long? modifiedUnixMs) => throw new StorageException.Unsupported();
        public void DiscardOutput(string outputId) { }
        public void EndTransfer(string transfer) { }
        public ulong? FreeSpace() => null;
    }
}
