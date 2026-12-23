// Files the editor shows as pictures, by their extension: the ones Flutter decodes, SVG
// drawn by flutter_svg, and AVIF where the platform decodes it (its file card elsewhere).
// A pasted path, the keyboard's inserted images and embeds all go by these.
const imageExtensions = {'png', 'jpg', 'jpeg', 'gif', 'webp', 'bmp', 'svg', 'avif'};

// The image types a phone's keyboard may insert, with the extension each is stored under.
const insertableImageTypes = {
  'image/png': 'png',
  'image/jpeg': 'jpg',
  'image/gif': 'gif',
  'image/webp': 'webp',
  'image/svg+xml': 'svg',
  'image/avif': 'avif',
};

String _extension(String name) {
  final base = name.split('/').last;
  final dot = base.lastIndexOf('.');
  return dot < 0 ? '' : base.substring(dot + 1).toLowerCase();
}

bool isImageFile(String name) => imageExtensions.contains(_extension(name));

bool isSvgFile(String name) => _extension(name) == 'svg';
