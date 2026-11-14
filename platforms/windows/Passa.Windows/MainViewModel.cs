using System.Collections.ObjectModel;
using CommunityToolkit.Mvvm.ComponentModel;
using Passa.Core;

namespace Passa.Windows;

/// <summary>Runs work on the UI thread (DispatcherQueue in the app).</summary>
public interface IUiThread
{
    void Post(Action action);
}

/// <summary>
/// The whole app's state, fed by the core's events. Events arrive on the
/// core's event thread and are moved to the UI thread before anything
/// changes (architecture.md Â§4.3).
/// </summary>
public sealed partial class MainViewModel : ObservableObject, IDisposable
{
    readonly IUiThread ui;
    readonly PassaCore core;
    readonly Dictionary<string, TransferItem> transfers = [];
    readonly Dictionary<string, string> knownNames = [];
    bool applyingSnapshot;

    public MainViewModel(IUiThread ui, CoreConfig config, SecretStore secrets)
    {
        this.ui = ui;
        core = new PassaCore(config, new Listener(this), secrets);
        ApplySnapshot();
    }

    public ObservableCollection<DeviceItem> Devices { get; } = [];
    public ObservableCollection<TransferItem> Transfers { get; } = [];
    public ObservableCollection<TrustedItem> TrustedDevices { get; } = [];

    [ObservableProperty] private string thisDeviceName = "";
    [ObservableProperty] private string fingerprint = "";
    [ObservableProperty] private bool receiving;
    [ObservableProperty] private string? receiveFolder;
    [ObservableProperty] private string? pairingUri;
    [ObservableProperty] private ushort? port;
    [ObservableProperty] private string? lastError;
    /// <summary>A connected network Windows treats as Public, where it blocks other devices.</summary>
    [ObservableProperty] private string? publicNetworkName;
    /// <summary>Whether any transfer is running (the tray shows the "active" icon).</summary>
    [ObservableProperty] private bool hasActiveTransfers;

    public bool HasDevices => Devices.Count > 0;
    public bool HasTransfers => Transfers.Count > 0;

    /// <summary>An offer needs an answer: show the prompt.</summary>
    public event EventHandler<OfferPrompt>? OfferArrived;
    /// <summary>An offer was answered elsewhere (timeout, cancel): close its prompt.</summary>
    public event EventHandler<string>? OfferClosed;
    /// <summary>Show a verification code.</summary>
    public event EventHandler<VerificationPrompt>? VerificationStarted;
    /// <summary>The codes were compared: stop showing the code.</summary>
    public event EventHandler<(string DeviceId, bool Matched)>? VerificationEnded;
    /// <summary>A transfer finished, however it ended.</summary>
    public event EventHandler<TransferItem>? TransferEnded;

    public void Start()
    {
        core.Start();
        PublicNetworkName = NetworkCategory.PublicNetworkName();
        ApplySnapshot();
    }

    /// <summary>Sends files and folders; returns false (with LastError set) if it couldn't start.</summary>
    public bool Send(DeviceItem device, IReadOnlyList<string> paths)
    {
        if (paths.Count == 0)
        {
            return false;
        }
        try
        {
            var id = core.Send(device.Id, paths.Select(p => (SendItem)new SendItem.Path(p)).ToArray());
            var what = paths.Count == 1 ? Path.GetFileName(paths[0].TrimEnd('\\')) : $"{paths.Count} items";
            AddTransfer(new TransferItem(id, Direction.Sending, device.Name, what) { SentPaths = paths, DeviceId = device.Id });
            return true;
        }
        catch (CoreException e)
        {
            LastError = e.Message;
            return false;
        }
    }

    /// <summary>"Try again" on a finished card.</summary>
    public void Retry(TransferItem item)
    {
        var device = item.DeviceId is { } id ? Devices.FirstOrDefault(d => d.Id == id) : null;
        if (device != null)
        {
            Send(device, item.SentPaths);
        }
        else
        {
            LastError = $"{item.DeviceName} isn't nearby right now.";
        }
    }

    public void RespondToOffer(string transferId, bool accept) => Try(() => core.RespondToOffer(transferId, accept));

    public void Cancel(TransferItem item) => Try(() => core.CancelTransfer(item.Id));

    /// <summary>"Trust…" on an offer: starts comparing verification codes.</summary>
    public void Trust(string deviceId) => Try(() => core.TrustDevice(deviceId));

    public void ConfirmVerification(string deviceId, bool matched) => Try(() => core.ConfirmVerification(deviceId, matched));

    public void Untrust(string deviceId) => Try(() => core.UntrustDevice(deviceId));

    public void Block(string deviceId) => Try(() => core.BlockDevice(deviceId));

    public void ConnectAddress(string address) => Try(() => core.ConnectAddress(address));

    public void Rename(string name)
    {
        if (!string.IsNullOrWhiteSpace(name))
        {
            core.SetDeviceName(name.Trim());
        }
    }

    public void SetReceiveFolder(string folder) => core.SetReceiveFolder(folder);

    /// <summary>Wi-Fi joined, address changed: rediscover, and recheck whether the network is Public.</summary>
    public void NetworkChanged()
    {
        core.NetworkChanged();
        PublicNetworkName = NetworkCategory.PublicNetworkName();
        RefreshThisDevice();
    }

    partial void OnReceivingChanged(bool value)
    {
        if (!applyingSnapshot)
        {
            core.SetReceiving(value);
        }
    }

    public string NameOf(string deviceId) =>
        Devices.FirstOrDefault(d => d.Id == deviceId)?.Name
        ?? (knownNames.TryGetValue(deviceId, out var name) ? name : "the other device");

    void Try(Action action)
    {
        try
        {
            action();
        }
        catch (CoreException e)
        {
            LastError = e.Message;
        }
    }

    void ApplySnapshot()
    {
        applyingSnapshot = true;
        var me = core.ThisDevice();
        ThisDeviceName = me.Name;
        Fingerprint = me.Fingerprint;
        Receiving = me.Receiving;
        ReceiveFolder = me.ReceiveFolder;
        PairingUri = core.PairingUri();
        Port = me.Port;
        applyingSnapshot = false;

        foreach (var device in core.Devices())
        {
            Upsert(device);
        }
        RefreshTrusted();
    }

    void RefreshTrusted()
    {
        TrustedDevices.Clear();
        foreach (var device in core.TrustedDevices())
        {
            knownNames[device.Id] = device.Name;
            TrustedDevices.Add(TrustedItem.From(device));
        }
    }

    void Upsert(Device device)
    {
        knownNames[device.Id] = device.Name;
        var existing = Devices.FirstOrDefault(d => d.Id == device.Id);
        if (existing != null)
        {
            existing.Update(device);
        }
        else
        {
            // Trusted devices first, then by name.
            var item = new DeviceItem(device);
            var index = 0;
            while (index < Devices.Count && Compare(Devices[index], item) <= 0)
            {
                index++;
            }
            Devices.Insert(index, item);
            OnPropertyChanged(nameof(HasDevices));
        }
    }

    static int Compare(DeviceItem a, DeviceItem b)
    {
        if (a.IsTrusted != b.IsTrusted)
        {
            return a.IsTrusted ? -1 : 1;
        }
        return string.Compare(a.Name, b.Name, StringComparison.CurrentCultureIgnoreCase);
    }

    void AddTransfer(TransferItem item)
    {
        transfers[item.Id] = item;
        Transfers.Insert(0, item);
        OnPropertyChanged(nameof(HasTransfers));
        HasActiveTransfers = true;
    }

    TransferItem TransferFor(string id, Direction direction, string deviceName, string what)
    {
        if (!transfers.TryGetValue(id, out var item))
        {
            item = new TransferItem(id, direction, deviceName, what);
            AddTransfer(item);
        }
        return item;
    }

    internal void Handle(Event e)
    {
        switch (e)
        {
            case Event.DeviceFound found:
                Upsert(found.Device);
                break;
            case Event.DeviceUpdated updated:
                Upsert(updated.Device);
                break;
            case Event.DeviceLost lost:
                var gone = Devices.FirstOrDefault(d => d.Id == lost.Device);
                if (gone != null)
                {
                    Devices.Remove(gone);
                    OnPropertyChanged(nameof(HasDevices));
                }
                break;

            case Event.IncomingOffer offer:
                knownNames[offer.Offer.Sender] = offer.Offer.SenderName;
                TransferFor(offer.Transfer, Direction.Receiving, offer.Offer.SenderName, "Waiting for you to accept").Apply(
                    Wording.InProgress(Direction.Receiving, offer.Offer.SenderName, "Waiting for you to accept"));
                transfers[offer.Transfer].FileCount = offer.Offer.FileCount;
                transfers[offer.Transfer].TotalSize = offer.Offer.TotalSize;
                OfferArrived?.Invoke(this, new OfferPrompt(offer.Transfer, offer.Offer.Sender, offer.Offer.SenderName,
                    offer.Offer.SenderShortFingerprint, offer.Offer.FileCount, offer.Offer.TotalSize, offer.Offer.Names));
                break;
            case Event.OfferAutoAccepted auto:
                knownNames[auto.Offer.Sender] = auto.Offer.SenderName;
                var accepted = TransferFor(auto.Transfer, Direction.Receiving, auto.Offer.SenderName, Format.Files(auto.Offer.FileCount));
                accepted.FileCount = auto.Offer.FileCount;
                accepted.TotalSize = auto.Offer.TotalSize;
                break;
            case Event.OfferResolved resolved:
                OfferClosed?.Invoke(this, resolved.Transfer);
                if (resolved.Accepted && transfers.TryGetValue(resolved.Transfer, out var answered) && answered.Direction == Direction.Receiving)
                {
                    answered.Apply(Wording.InProgress(Direction.Receiving, answered.DeviceName, Format.Files(answered.FileCount)));
                }
                break;
            case Event.SendStarted started:
                if (transfers.TryGetValue(started.Transfer, out var sending))
                {
                    sending.FileCount = started.FileCount;
                    sending.TotalSize = started.TotalSize;
                    var skipped = started.Skipped.Length > 0 ? $" · {started.Skipped.Length} skipped" : "";
                    sending.Apply(Wording.InProgress(Direction.Sending, sending.DeviceName,
                        $"{Format.Files(started.FileCount)} · {Format.Size(started.TotalSize)}{skipped}"));
                }
                break;

            case Event.TransferProgress progress:
                if (transfers.TryGetValue(progress.Transfer, out var running))
                {
                    running.Progress(progress.BytesDone, progress.BytesTotal, progress.BytesPerSec);
                }
                break;
            case Event.FileFinished file when file.Failure != null:
                if (transfers.TryGetValue(file.Transfer, out var withFailure))
                {
                    withFailure.FailedFiles.Add((file.Path, file.Failure!));
                }
                break;
            case Event.TransferFinished finished:
                if (transfers.TryGetValue(finished.Transfer, out var done))
                {
                    var facts = new TransferFacts(finished.Direction, done.DeviceName, done.FileCount, done.TotalSize,
                        DateTimeOffset.Now - done.StartedAt, done.FailedFiles, ReceiveFolder);
                    done.Apply(Wording.Finished(facts, finished.Outcome));
                    HasActiveTransfers = Transfers.Any(t => t.IsActive);
                    TransferEnded?.Invoke(this, done);
                }
                break;

            case Event.VerificationCode code:
                VerificationStarted?.Invoke(this, new VerificationPrompt(code.Device, NameOf(code.Device), code.Code, code.RequestedByPeer));
                break;
            case Event.VerificationFinished verified:
                VerificationEnded?.Invoke(this, (verified.Device, verified.Matched));
                break;
            case Event.TrustChanged:
                RefreshTrusted();
                foreach (var device in core.Devices())
                {
                    Upsert(device);
                }
                break;

            case Event.Error error:
                LastError = error.Message;
                break;
        }

        // Name, receiving and port changes don't have their own events.
        if (e is Event.Error or Event.DeviceFound or Event.TrustChanged)
        {
            var me = core.ThisDevice();
            applyingSnapshot = true;
            ThisDeviceName = me.Name;
            Receiving = me.Receiving;
            ReceiveFolder = me.ReceiveFolder;
            PairingUri = core.PairingUri();
            Port = me.Port;
            applyingSnapshot = false;
        }
    }

    /// <summary>Re-reads this device's name, receive folder and pairing link (after settings changes).</summary>
    public void RefreshThisDevice() => ui.Post(() =>
    {
        var me = core.ThisDevice();
        applyingSnapshot = true;
        ThisDeviceName = me.Name;
        Receiving = me.Receiving;
        ReceiveFolder = me.ReceiveFolder;
        PairingUri = core.PairingUri();
        Port = me.Port;
        applyingSnapshot = false;
    });

    public void Dispose() => core.Dispose();

    /// <summary>Moves each event from the core's event thread to the UI thread.</summary>
    sealed class Listener(MainViewModel owner) : EventListener
    {
        public void OnEvent(Event @event) => owner.ui.Post(() => owner.Handle(@event));
    }
}
