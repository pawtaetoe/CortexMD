#include "my_application.h"

#include <flutter_linux/flutter_linux.h>

#include "flutter/generated_plugin_registrant.h"

// Links the OS opens CortexMD with reach Dart here (lib/src/core/os_links.dart).
static const char kLinksChannel[] = "cortexmd/links";
static const char kLinkScheme[] = "cortexmd://";

struct _MyApplication {
  GtkApplication parent_instance;
  char** dart_entrypoint_arguments;
  // The one window, once made.
  GtkWindow* window;
  FlMethodChannel* links;
};

G_DEFINE_TYPE(MyApplication, my_application, GTK_TYPE_APPLICATION)

// Whether the session is GNOME, on X11 or Wayland.
static gboolean desktop_is_gnome() {
  const gchar* desktop = g_getenv("XDG_CURRENT_DESKTOP");
  return desktop != nullptr && g_strrstr(desktop, "GNOME") != nullptr;
}

// Draws GTK's header bar dark when GNOME's style is dark.
static void follow_gnome_dark_style() {
  GSettingsSchemaSource* source = g_settings_schema_source_get_default();
  if (source == nullptr) return;
  g_autoptr(GSettingsSchema) schema = g_settings_schema_source_lookup(
      source, "org.gnome.desktop.interface", TRUE);
  if (schema == nullptr || !g_settings_schema_has_key(schema, "color-scheme")) {
    return;
  }
  g_autoptr(GSettings) settings =
      g_settings_new("org.gnome.desktop.interface");
  g_autofree gchar* scheme = g_settings_get_string(settings, "color-scheme");
  if (g_strcmp0(scheme, "prefer-dark") == 0) {
    g_object_set(gtk_settings_get_default(),
                 "gtk-application-prefer-dark-theme", TRUE, nullptr);
  }
}

// Called when first Flutter frame received.
static void first_frame_cb(MyApplication* self, FlView* view) {
  gtk_widget_show(gtk_widget_get_toplevel(GTK_WIDGET(view)));
}

// Implements GApplication::activate.
static void my_application_activate(GApplication* application) {
  MyApplication* self = MY_APPLICATION(application);
  if (self->window != nullptr) {
    gtk_window_present(self->window);
    return;
  }
  GtkWindow* window =
      GTK_WINDOW(gtk_application_window_new(GTK_APPLICATION(application)));
  self->window = window;

  // A header bar only on GNOME, whose windows all have one. Elsewhere (KDE,
  // tiling window managers) the window manager draws its own title bar, in the
  // desktop's theme, instead of GTK's light Adwaita one.
  if (desktop_is_gnome()) {
    follow_gnome_dark_style();
    GtkHeaderBar* header_bar = GTK_HEADER_BAR(gtk_header_bar_new());
    gtk_widget_show(GTK_WIDGET(header_bar));
    gtk_header_bar_set_title(header_bar, "CortexMD");
    gtk_header_bar_set_show_close_button(header_bar, TRUE);
    gtk_window_set_titlebar(window, GTK_WIDGET(header_bar));
  } else {
    gtk_window_set_title(window, "CortexMD");
  }

  // The Tauri app's window size and smallest size.
  gtk_window_set_default_size(window, 1280, 800);
  GdkGeometry smallest = {};
  smallest.min_width = 640;
  smallest.min_height = 480;
  gtk_window_set_geometry_hints(window, nullptr, &smallest, GDK_HINT_MIN_SIZE);

  g_autoptr(FlDartProject) project = fl_dart_project_new();
  fl_dart_project_set_dart_entrypoint_arguments(
      project, self->dart_entrypoint_arguments);

  FlView* view = fl_view_new(project);
  GdkRGBA background_color;
  // Background defaults to black, override it here if necessary, e.g. #00000000
  // for transparent.
  gdk_rgba_parse(&background_color, "#000000");
  fl_view_set_background_color(view, &background_color);
  gtk_widget_show(GTK_WIDGET(view));
  gtk_container_add(GTK_CONTAINER(window), GTK_WIDGET(view));

  // Show the window when Flutter renders.
  // Requires the view to be realized so we can start rendering.
  g_signal_connect_swapped(view, "first-frame", G_CALLBACK(first_frame_cb),
                           self);
  gtk_widget_realize(GTK_WIDGET(view));

  fl_register_plugins(FL_PLUGIN_REGISTRY(view));

  g_autoptr(FlStandardMethodCodec) codec = fl_standard_method_codec_new();
  self->links = fl_method_channel_new(
      fl_engine_get_binary_messenger(fl_view_get_engine(view)), kLinksChannel,
      FL_METHOD_CODEC(codec));

  gtk_widget_grab_focus(GTK_WIDGET(view));
}

// Implements GApplication::command_line, in the running app for its own launch
// and for each later one, which GApplication hands over and then ends.
static gint my_application_command_line(GApplication* application,
                                        GApplicationCommandLine* command_line) {
  MyApplication* self = MY_APPLICATION(application);
  gint argc = 0;
  g_auto(GStrv) argv =
      g_application_command_line_get_arguments(command_line, &argc);
  if (self->window == nullptr) {
    // Strip out the first argument as it is the binary name.
    self->dart_entrypoint_arguments = g_strdupv(argc > 0 ? argv + 1 : argv);
    g_application_activate(application);
    return 0;
  }
  for (gint i = 1; i < argc; i++) {
    if (g_str_has_prefix(argv[i], kLinkScheme)) {
      g_autoptr(FlValue) link = fl_value_new_string(argv[i]);
      fl_method_channel_invoke_method(self->links, "open", link, nullptr,
                                      nullptr, nullptr);
    }
  }
  gtk_window_present(self->window);
  return 0;
}

// Implements GApplication::startup.
static void my_application_startup(GApplication* application) {
  // MyApplication* self = MY_APPLICATION(object);

  // Perform any actions required at application startup.

  G_APPLICATION_CLASS(my_application_parent_class)->startup(application);
}

// Implements GApplication::shutdown.
static void my_application_shutdown(GApplication* application) {
  // MyApplication* self = MY_APPLICATION(object);

  // Perform any actions required at application shutdown.

  G_APPLICATION_CLASS(my_application_parent_class)->shutdown(application);
}

// Implements GObject::dispose.
static void my_application_dispose(GObject* object) {
  MyApplication* self = MY_APPLICATION(object);
  g_clear_pointer(&self->dart_entrypoint_arguments, g_strfreev);
  g_clear_object(&self->links);
  G_OBJECT_CLASS(my_application_parent_class)->dispose(object);
}

static void my_application_class_init(MyApplicationClass* klass) {
  G_APPLICATION_CLASS(klass)->activate = my_application_activate;
  G_APPLICATION_CLASS(klass)->command_line = my_application_command_line;
  G_APPLICATION_CLASS(klass)->startup = my_application_startup;
  G_APPLICATION_CLASS(klass)->shutdown = my_application_shutdown;
  G_OBJECT_CLASS(klass)->dispose = my_application_dispose;
}

static void my_application_init(MyApplication* self) {}

MyApplication* my_application_new() {
  // Set the program name to the application ID, which helps various systems
  // like GTK and desktop environments map this running application to its
  // corresponding .desktop file. This ensures better integration by allowing
  // the application to be recognized beyond its binary name.
  g_set_prgname(APPLICATION_ID);

  // A second launch, as by a cortexmd:// link, hands its arguments to the
  // running app over D-Bus and quits.
#ifdef CORTEXMD_SINGLE_INSTANCE
  GApplicationFlags flags = G_APPLICATION_HANDLES_COMMAND_LINE;
#else
  GApplicationFlags flags = static_cast<GApplicationFlags>(
      G_APPLICATION_NON_UNIQUE | G_APPLICATION_HANDLES_COMMAND_LINE);
#endif
  return MY_APPLICATION(g_object_new(my_application_get_type(),
                                     "application-id", APPLICATION_ID, "flags",
                                     flags, nullptr));
}
