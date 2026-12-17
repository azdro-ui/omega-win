# on: the panel's Turbo switch on (stress.ps1 restores the user's file afterwards)
# forget: the test target's saved learning out of games.json (the user's games stay)
import json, os, sys
home = os.path.join(os.environ['USERPROFILE'], '.omega')
if sys.argv[1] == 'on':
    p = os.path.join(home, 'settings.json')
    v = json.load(open(p, encoding='utf-8-sig')); v.setdefault('turbo', {})['enabled'] = True
    json.dump(v, open(p, 'w', encoding='utf-8'), indent=2)
else:
    p = os.path.join(home, 'turbo', 'games.json')
    if os.path.exists(p):
        v = json.load(open(p, encoding='utf-8-sig'))
        if v.pop('omega-turbo', None) is not None: json.dump(v, open(p, 'w', encoding='utf-8'), indent=2)
