namespace Passa.Windows;

/// <summary>
/// Whether Windows treats a connected network as Public. On Public networks
/// Windows Firewall blocks incoming connections, and Passa's firewall rule
/// covers Private networks only, so other devices can't reach this PC
/// (design canvas: "Windows: firewall help, Public network").
/// </summary>
public static class NetworkCategory
{
    // The Network List Manager (netlistmgr.h), through its IDispatch interface.
    static readonly Guid NetworkListManager = new("DCB00C01-570F-4A9B-8D69-199FDBA5723B");
    const int ConnectedNetworks = 1; // NLM_ENUM_NETWORK_CONNECTED
    const int Public = 0; // NLM_NETWORK_CATEGORY_PUBLIC

    /// <summary>The name of a connected network set to Public, or null if there's none (or it can't be told).</summary>
    public static string? PublicNetworkName()
    {
        try
        {
            var type = Type.GetTypeFromCLSID(NetworkListManager);
            if (type == null)
            {
                return null;
            }
            dynamic manager = Activator.CreateInstance(type)!;
            foreach (dynamic network in manager.GetNetworks(ConnectedNetworks))
            {
                if ((int)network.GetCategory() == Public)
                {
                    return (string)network.GetName();
                }
            }
        }
        catch (Exception)
        {
            // Not knowing is fine: the firewall help still lists this case.
        }
        return null;
    }
}
