using System.ComponentModel;
using Pitboard.Core;

namespace Pitboard.Windows;

// An account under In Your Order, with the tool it belongs to where more than one tool's accounts
// are listed, and the moves that put it a place up or down.
public sealed partial class OrderedAccountRow(OrderedAccount account, string tool) : INotifyPropertyChanged
{
    private OrderedAccount _account = account;

    public event PropertyChangedEventHandler? PropertyChanged;

    public string Qualified { get; } = account.Qualified;

    public string AutomationId => $"settings.order.{Qualified}";

    public string UpAutomationId => $"settings.order.{Qualified}.up";

    public string DownAutomationId => $"settings.order.{Qualified}.down";

    public string Title => _account.Title;

    public string Tool { get; private set; } = tool;

    public string UpLabel => _account.UpLabel;

    public string DownLabel => _account.DownLabel;

    public bool CanMoveUp => _account.Up is not null;

    public bool CanMoveDown => _account.Down is not null;

    public Intent? Up => _account.Up;

    public Intent? Down => _account.Down;

    public void Show(OrderedAccount account, string tool)
    {
        if (Structural.Equal(account, _account) && tool == Tool)
        {
            return;
        }

        _account = account;
        Tool = tool;
        PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(string.Empty));
    }
}
