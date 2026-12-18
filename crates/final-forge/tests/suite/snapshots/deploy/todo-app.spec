# Made by Final Forge (Project > Deployment). Build: rpmbuild -bb --define "rootsrc <tree>" this.spec
%global debug_package %{nil}
%global __strip /bin/true
%define _build_id_links none

Name:           todo-app
Version:        1.2.0
Release:        1
Summary:        Tasks, done
License:        MIT
URL:            https://example.com/todo
BuildArch:      x86_64
Vendor:         Example Ltd
Packager:       Ada Lovelace <ada@example.com>
Requires:       gtk3

%description
Tasks, done.

%install
mkdir -p %{buildroot}
cp -a %{rootsrc}/. %{buildroot}/

%post
if command -v update-desktop-database >/dev/null 2>&1; then update-desktop-database -q /usr/share/applications || :; fi
if command -v update-mime-database >/dev/null 2>&1; then update-mime-database /usr/share/mime || :; fi

%postun
if command -v update-desktop-database >/dev/null 2>&1; then update-desktop-database -q /usr/share/applications || :; fi

%files
"/usr/bin/todo-app"
"/usr/share/applications/com.example.todo_app.desktop"
"/usr/share/icons/hicolor/256x256/apps/todo-app.png"
"/usr/share/metainfo/com.example.todo_app.metainfo.xml"
"/usr/share/mime/packages/todo-app.xml"
%license "/usr/share/licenses/todo-app/LICENSE"
"/usr/share/todo-app/assets/img/logo.png"
"/usr/share/todo-app/readme.md"
%dir "/usr/share/todo-app"
%dir "/usr/share/todo-app/assets"
%dir "/usr/share/todo-app/assets/img"
