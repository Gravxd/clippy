fx_version 'cerulean'
game 'gta5'
lua54 'yes'
use_experimental_fxv2_oal 'yes'

name 'clippy_fivem'
author 'Clippy'
description 'Sends kills, deaths and custom moments to the Clippy desktop recorder (https://github.com/Gravxd/clippy)'
version '1.0.0'
repository 'https://github.com/Gravxd/clippy'

dependency 'ox_lib'

shared_script '@ox_lib/init.lua'
client_script 'client/main.lua'
server_script 'server/main.lua'

ui_page 'html/index.html'

files {
    'html/index.html',
    'html/style.css',
    'html/app.js',
    'data/*.lua',
    'modules/*.lua',
    'client/*.lua',
    'bridge/*.lua',
}
