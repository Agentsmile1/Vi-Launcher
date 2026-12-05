using System.Windows;
using System.Windows.Threading;
using ViWallncher.Services;

namespace ViWallncher;

public partial class App : Application
{
    protected override void OnStartup(StartupEventArgs e)
    {
        DispatcherUnhandledException += OnUnhandled;
        AppDomain.CurrentDomain.UnhandledException += (_, args) =>
            AppLog.Write("[!!] fatal: " + args.ExceptionObject);
        TaskScheduler.UnobservedTaskException += (_, args) =>
        {
            // A failed background task must not take the window down unnoticed.
            AppLog.Write("[!!] background task failed: " + args.Exception);
            args.SetObserved();
        };
        AppLog.Write($"--- Vi Wallncher started ({DateTime.Now:yyyy-MM-dd HH:mm:ss}) ---");
        base.OnStartup(e);
    }

    private void OnUnhandled(object sender, DispatcherUnhandledExceptionEventArgs e)
    {
        AppLog.Write("[!!] unhandled: " + e.Exception);
        MessageBox.Show(e.Exception.Message, "Vi Wallncher", MessageBoxButton.OK, MessageBoxImage.Error);
        e.Handled = true;
    }
}
